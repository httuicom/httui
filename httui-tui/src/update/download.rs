use std::time::Duration;

use super::error::{UpdateError, UpdateResult};

/// Upper bound for the manifest body.
pub const MANIFEST_LIMIT: u64 = 1024 * 1024;

/// Upper bound for a release asset. Assets are verified in memory
/// before anything touches disk, so this caps peak memory.
pub const ASSET_LIMIT: u64 = 1024 * 1024 * 1024;

/// Fetches a URL into memory. `on_length` fires once with the announced
/// body size (if any) before the body is read.
pub trait Fetcher {
    async fn fetch(
        &self,
        url: &str,
        limit: u64,
        on_length: &mut dyn FnMut(Option<u64>),
    ) -> UpdateResult<Vec<u8>>;
}

pub struct HttpFetcher {
    client: reqwest::Client,
}

impl HttpFetcher {
    pub fn new() -> UpdateResult<Self> {
        Self::from_builder(reqwest::Client::builder())
    }

    fn from_builder(builder: reqwest::ClientBuilder) -> UpdateResult<Self> {
        let client = builder
            .use_rustls_tls()
            .user_agent(concat!("httui-tui/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| UpdateError::Client(e.to_string()))?;
        Ok(Self { client })
    }
}

impl Fetcher for HttpFetcher {
    async fn fetch(
        &self,
        url: &str,
        limit: u64,
        on_length: &mut dyn FnMut(Option<u64>),
    ) -> UpdateResult<Vec<u8>> {
        let network = |e: reqwest::Error| UpdateError::Network {
            url: url.to_string(),
            message: e.to_string(),
        };
        let too_large = || UpdateError::TooLarge {
            url: url.to_string(),
            limit_mb: limit / (1024 * 1024),
        };

        let mut response = self.client.get(url).send().await.map_err(network)?;
        let status = response.status();
        if !status.is_success() {
            return Err(UpdateError::HttpStatus {
                url: url.to_string(),
                status: status.as_u16(),
            });
        }
        let length = response.content_length();
        if length.is_some_and(|len| len > limit) {
            return Err(too_large());
        }
        on_length(length);

        let mut body = Vec::with_capacity(length.unwrap_or(0) as usize);
        while let Some(chunk) = response.chunk().await.map_err(network)? {
            if (body.len() + chunk.len()) as u64 > limit {
                return Err(too_large());
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}

/// `12.3 MB` style size for progress lines.
pub fn format_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Serves each canned raw HTTP response to one connection, in order.
    fn serve(responses: Vec<Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for response in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let mut seen = Vec::new();
                while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = stream.read(&mut buf).unwrap();
                    if n == 0 {
                        break;
                    }
                    seen.extend_from_slice(&buf[..n]);
                }
                let _ = stream.write_all(&response);
            }
        });
        format!("http://{addr}")
    }

    fn response(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
        let mut raw =
            format!("HTTP/1.1 {status}\r\nConnection: close\r\n{headers}\r\n").into_bytes();
        raw.extend_from_slice(body);
        raw
    }

    fn fetcher() -> HttpFetcher {
        HttpFetcher::from_builder(reqwest::Client::builder().no_proxy()).unwrap()
    }

    #[tokio::test]
    async fn fetches_body_and_reports_length() {
        let base = serve(vec![response("200 OK", "Content-Length: 5\r\n", b"hello")]);
        let mut seen = None;
        let body = fetcher()
            .fetch(&format!("{base}/latest.json"), 100, &mut |len| seen = len)
            .await
            .unwrap();
        assert_eq!(body, b"hello");
        assert_eq!(seen, Some(5));
    }

    #[tokio::test]
    async fn non_success_status_is_an_error() {
        let base = serve(vec![response(
            "404 Not Found",
            "Content-Length: 0\r\n",
            b"",
        )]);
        let url = format!("{base}/missing");
        let err = fetcher().fetch(&url, 100, &mut |_| {}).await.unwrap_err();
        assert!(
            matches!(err, UpdateError::HttpStatus { status: 404, .. }),
            "{err}"
        );
    }

    #[tokio::test]
    async fn announced_length_over_the_limit_is_refused_up_front() {
        let base = serve(vec![response("200 OK", "Content-Length: 4194304\r\n", b"")]);
        let mut called = false;
        let err = fetcher()
            .fetch(&base, 2 * 1024 * 1024, &mut |_| called = true)
            .await
            .unwrap_err();
        assert!(
            matches!(err, UpdateError::TooLarge { limit_mb: 2, .. }),
            "{err}"
        );
        assert!(!called);
    }

    #[tokio::test]
    async fn streamed_body_over_the_limit_is_refused() {
        let body = vec![b'x'; 64];
        let base = serve(vec![response("200 OK", "", &body)]);
        let mut seen = Some(0);
        let err = fetcher()
            .fetch(&base, 10, &mut |len| seen = len)
            .await
            .unwrap_err();
        assert!(matches!(err, UpdateError::TooLarge { .. }), "{err}");
        assert_eq!(seen, None);
    }

    #[tokio::test]
    async fn connection_failure_is_a_network_error() {
        let addr = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap()
        };
        let err = fetcher()
            .fetch(&format!("http://{addr}/x"), 10, &mut |_| {})
            .await
            .unwrap_err();
        assert!(matches!(err, UpdateError::Network { .. }), "{err}");
    }

    #[test]
    fn production_client_builds() {
        assert!(HttpFetcher::new().is_ok());
    }

    #[test]
    fn sizes_render_in_megabytes() {
        assert_eq!(format_mb(0), "0.0 MB");
        assert_eq!(format_mb(12_897_484), "12.3 MB");
    }
}
