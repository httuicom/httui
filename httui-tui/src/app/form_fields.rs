//! [`FormFields`] for each modal form: which `LineEdit` the focused
//! control stores its value in, and where its open input lives.

use super::form_input::FormFields;
use super::{
    ConnectionFormFocus, ConnectionFormState, DbSettingsState, EnvCloneFormFocus,
    EnvCloneFormState, EnvFormState, TextInput, VarFormFocus, VarFormState, VaultCloneFormFocus,
    VaultCloneFormState, VaultCreateFormFocus, VaultCreateFormState, VaultMissingSecretsState,
};
use crate::vim::lineedit::LineEdit;

impl FormFields for EnvFormState {
    fn focused_line(&mut self) -> Option<&mut LineEdit> {
        Some(&mut self.name)
    }
    fn input_slot(&mut self) -> &mut Option<TextInput> {
        &mut self.input
    }
}

impl FormFields for ConnectionFormState {
    fn focused_line(&mut self) -> Option<&mut LineEdit> {
        match self.focus {
            ConnectionFormFocus::Name => Some(&mut self.name),
            ConnectionFormFocus::Host => Some(&mut self.host),
            ConnectionFormFocus::Port => Some(&mut self.port),
            ConnectionFormFocus::Database => Some(&mut self.database_name),
            ConnectionFormFocus::Username => Some(&mut self.username),
            ConnectionFormFocus::Password => Some(&mut self.password),
            ConnectionFormFocus::Description => Some(&mut self.description),
            ConnectionFormFocus::Driver | ConnectionFormFocus::Readonly => None,
        }
    }
    fn input_slot(&mut self) -> &mut Option<TextInput> {
        &mut self.input
    }
}

impl FormFields for VaultCreateFormState {
    fn focused_line(&mut self) -> Option<&mut LineEdit> {
        Some(match self.focus {
            VaultCreateFormFocus::Parent => &mut self.parent,
            VaultCreateFormFocus::Name => &mut self.name,
        })
    }
    fn input_slot(&mut self) -> &mut Option<TextInput> {
        &mut self.input
    }
}

impl FormFields for VaultCloneFormState {
    fn focused_line(&mut self) -> Option<&mut LineEdit> {
        Some(match self.focus {
            VaultCloneFormFocus::Url => &mut self.url,
            VaultCloneFormFocus::Parent => &mut self.parent,
        })
    }
    fn input_slot(&mut self) -> &mut Option<TextInput> {
        &mut self.input
    }
}

impl FormFields for VaultMissingSecretsState {
    fn focused_line(&mut self) -> Option<&mut LineEdit> {
        if !self.editing {
            return None;
        }
        self.items.get_mut(self.selected).map(|r| &mut r.value)
    }
    fn input_slot(&mut self) -> &mut Option<TextInput> {
        &mut self.input
    }
}

impl FormFields for DbSettingsState {
    fn focused_line(&mut self) -> Option<&mut LineEdit> {
        if self.fields.is_empty() || self.focused_is_choice() {
            return None;
        }
        Some(self.focused_input_mut())
    }
    fn input_slot(&mut self) -> &mut Option<TextInput> {
        &mut self.input
    }
}

impl FormFields for EnvCloneFormState {
    fn focused_line(&mut self) -> Option<&mut LineEdit> {
        match self.focus {
            EnvCloneFormFocus::Name => Some(&mut self.name),
            EnvCloneFormFocus::Vars => None,
        }
    }
    fn input_slot(&mut self) -> &mut Option<TextInput> {
        &mut self.input
    }
}

impl FormFields for VarFormState {
    fn focused_line(&mut self) -> Option<&mut LineEdit> {
        match self.focus {
            VarFormFocus::Key => Some(&mut self.key),
            VarFormFocus::Value => Some(&mut self.value),
            VarFormFocus::Secret => None,
        }
    }
    fn input_slot(&mut self) -> &mut Option<TextInput> {
        &mut self.input
    }
}
