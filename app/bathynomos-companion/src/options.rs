//! The settings of the app, and the plugins that the player added.

use std::pin::Pin;
use std::thread;

use bathynomos_prepare::Interrupt;
use bathynomos_prepare::plugin::{Plugin, PluginOption, StoreError, Value};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QList, QString, QStringList, QUrl, QVariant};
use tracing::{error, warn};

use crate::bridge::ffi::{Options, Refusal};
use crate::home::{Home, home};
use crate::language;
use crate::preparation::{map, path_of};

pub struct OptionsRust {
    /// Whether what the player changes is kept: it is not in a second window of the app.
    pub(crate) available: bool,
    pub(crate) developer: bool,
    pub(crate) plugins: QList<QVariant>,
    pub(crate) adding: bool,
    /// Why the last plugin was not added.
    pub(crate) refusal: Refusal,
    pub(crate) detail: QString,
}

impl Default for OptionsRust {
    fn default() -> Self {
        Self {
            available: home().is_some(),
            developer: home().is_some_and(|home| home.settings().developer),
            plugins: home().map(shown).unwrap_or_default(),
            adding: false,
            refusal: Refusal::None,
            detail: QString::default(),
        }
    }
}

impl Options {
    pub fn choose_developer(mut self: Pin<&mut Self>, developer: bool) {
        let Some(home) = home().filter(|_| self.developer != developer) else {
            return;
        };
        if let Err(error) = home.change(|settings| settings.developer = developer) {
            error!(%error, "the settings are not kept");
        }
        self.as_mut().rust_mut().developer = developer;
        self.developer_changed();
    }

    pub fn add_plugin(mut self: Pin<&mut Self>, archive: &QUrl) {
        let (Some(home), Some(archive)) = (home(), path_of(archive)) else {
            return;
        };
        if self.adding {
            return;
        }
        let window = self.qt_thread();
        // A plugin can be large.
        let adding = thread::Builder::new().name("plugin".into()).spawn(move || {
            let added = home.plugins().add(&archive, &Interrupt::new());
            // The window may be gone.
            let _ = window.queue(move |options| options.added(added));
        });
        match adding {
            Ok(_) => {
                self.as_mut().refuse(Refusal::None, "");
                self.set_adding(true);
            }
            Err(error) => error!(%error, "no thread can start"),
        }
    }

    fn added(mut self: Pin<&mut Self>, added: Result<Plugin, StoreError>) {
        self.as_mut().set_adding(false);
        if let Err(error) = added {
            warn!(%error, "a plugin is not added");
            let refusal = match &error {
                StoreError::NotAPlugin => Refusal::NotAPlugin,
                StoreError::Damaged | StoreError::Stopped => Refusal::Damaged,
                StoreError::TooLarge => Refusal::TooLarge,
                StoreError::Manifest(_) | StoreError::Tree(_) => Refusal::Invalid,
                StoreError::Io(_) => Refusal::NotKept,
            };
            let detail = match refusal {
                Refusal::Invalid => error.to_string(),
                _ => String::new(),
            };
            self.as_mut().refuse(refusal, &detail);
        }
        self.refresh_plugins();
    }

    pub fn remove_plugin(self: Pin<&mut Self>, plugin: &QString) {
        self.change(plugin, |home, plugin| home.plugins().remove(plugin));
    }

    pub fn use_plugin(mut self: Pin<&mut Self>, plugin: &QString, used: bool) {
        let Some(home) = home() else {
            return;
        };
        let id = plugin.to_string();
        let kept = home.change(|settings| {
            if used {
                settings.off.remove(&id);
            } else {
                settings.off.insert(id);
            }
        });
        if let Err(error) = kept {
            error!(%error, "the settings are not kept");
        }
        self.as_mut().refresh_plugins();
    }

    pub fn choose_option(
        self: Pin<&mut Self>,
        plugin: &QString,
        option: &QString,
        value: &QVariant,
    ) {
        let id = option.to_string();
        self.change(plugin, |home, plugin| {
            let option = plugin.manifest.options.iter().find(|it| it.id == id);
            let Some(option) = option.cloned() else {
                return Ok(());
            };
            let value = match &option.default {
                Value::Switch(_) => value.value().map(Value::Switch),
                Value::Number(_) => value.value().map(Value::Number),
                Value::Text(_) => value
                    .value::<QString>()
                    .map(|text| Value::Text(text.to_string())),
            };
            if let Some(value) = value.filter(|value| option.takes(value)) {
                plugin.choose(&option, value);
            }
            home.plugins().keep(plugin)
        });
    }

    pub fn give_file(self: Pin<&mut Self>, plugin: &QString, asked: &QString, file: &QUrl) {
        let id = asked.to_string();
        self.change(plugin, |home, plugin| {
            let asked = plugin.manifest.files.iter().find(|it| it.id == id);
            if let Some(asked) = asked.cloned() {
                plugin.give(&asked, path_of(file));
            }
            home.plugins().keep(plugin)
        });
    }

    fn change(
        self: Pin<&mut Self>,
        id: &QString,
        change: impl FnOnce(&Home, &mut Plugin) -> std::io::Result<()>,
    ) {
        let Some(home) = home() else {
            return;
        };
        let id = id.to_string();
        let plugins = home.plugins().list().unwrap_or_default();
        if let Some(mut plugin) = plugins.into_iter().find(|it| it.manifest.id == id)
            && let Err(error) = change(home, &mut plugin)
        {
            error!(id, %error, "a change of a plugin is not kept");
        }
        self.refresh_plugins();
    }

    pub fn refresh_plugins(mut self: Pin<&mut Self>) {
        let plugins = home().map(shown).unwrap_or_default();
        if self.plugins != plugins {
            self.as_mut().rust_mut().plugins = plugins;
            self.plugins_changed();
        }
    }

    fn set_adding(mut self: Pin<&mut Self>, adding: bool) {
        self.as_mut().rust_mut().adding = adding;
        self.adding_changed();
    }

    fn refuse(mut self: Pin<&mut Self>, refusal: Refusal, detail: &str) {
        self.as_mut().rust_mut().refusal = refusal;
        self.as_mut().rust_mut().detail = QString::from(detail);
        self.as_mut().refusal_changed();
        self.detail_changed();
    }
}

/// The plugins as the window shows them.
fn shown(home: &Home) -> QList<QVariant> {
    let language = language::spoken();
    let off = home.settings().off;
    let plugins = home.plugins().list().unwrap_or_else(|error| {
        error!(%error, "the plugins cannot be read");
        Vec::new()
    });
    let plugins = plugins.iter().map(|plugin| {
        let manifest = &plugin.manifest;
        let options = manifest.options.iter();
        let options = options.map(|option| shown_option(plugin, option, &language));
        let files = manifest.files.iter().map(|asked| {
            let path = plugin.file(asked).and_then(|path| path.file_name());
            map(&[
                ("id", text(&asked.id)),
                ("label", text(manifest.translated(&asked.label, &language))),
                ("required", QVariant::from(&asked.required)),
                ("file", text(&path.unwrap_or_default().to_string_lossy())),
            ])
        });
        map(&[
            ("id", text(&manifest.id)),
            ("name", text(&manifest.name)),
            ("version", text(&manifest.version)),
            ("runs", QVariant::from(&manifest.exec.is_some())),
            ("used", QVariant::from(&!off.contains(&manifest.id))),
            ("options", list(options)),
            ("files", list(files)),
        ])
    });
    plugins.collect::<Vec<_>>().into()
}

fn shown_option(plugin: &Plugin, option: &PluginOption, language: &str) -> QVariant {
    let translated = |it: &str| QString::from(plugin.manifest.translated(it, language));
    let value = match plugin.value(option) {
        Value::Switch(on) => QVariant::from(on),
        Value::Number(number) => QVariant::from(number),
        Value::Text(value) => text(value),
    };
    let choices = option.choices.iter().map(|choice| text(choice));
    let labels = option.choices.iter().map(|choice| translated(choice));
    map(&[
        ("id", text(&option.id)),
        ("label", QVariant::from(&translated(&option.label))),
        ("value", value),
        ("choices", list(choices)),
        (
            "labels",
            QVariant::from(&QStringList::from(&labels.collect::<QList<_>>())),
        ),
    ])
}

fn text(text: &str) -> QVariant {
    QVariant::from(&QString::from(text))
}

fn list(items: impl Iterator<Item = QVariant>) -> QVariant {
    QVariant::from(&QList::from(items.collect::<Vec<_>>()))
}
