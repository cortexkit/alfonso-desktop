//! Opens the same rules and history as Sign-ins & keys, for the connection
//! named by the account line on the installed plugin's Catalog page.

use alfonso_core::panes::catalog::{Pick, installed_row};
use alfonso_core::panes::connection_rules::RULES_AND_HISTORY;
use alfonso_core::wire::cloud_catalog::browse::{Kind, Package};
use rune::{El, Tx, col, row};

use crate::panes::sign_ins::services::{self, Service};
use crate::state::App;
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{CATALOG_CONNECTION_ROW, S8};

pub(super) struct Target {
    service: Service,
    credential: Option<String>,
    url: Option<String>,
    account: Option<String>,
}

impl Target {
    pub(super) fn for_package(s: &App, package: &Package) -> Vec<Self> {
        if package.kind != Kind::Plugin
            || installed_row(package, s.data.cloud_catalog.installed.as_ref()).is_none()
        {
            return Vec::new();
        }
        s.data
            .connections
            .overview
            .iter()
            .flat_map(|overview| &overview.connections)
            .filter(|connection| connection.plugin.as_deref() == Some(package.name.as_str()))
            .filter_map(|connection| {
                let (service, row) = services::for_connection(s, connection)?;
                let names = s.panes.sign_ins.vault.names();
                let account = services::account(&service).or_else(|| {
                    let row = row?;
                    names.account(row).or_else(|| names.label(row))
                });
                Some(Self {
                    account: account
                        .filter(|name| !name.trim().is_empty())
                        .map(str::to_owned),
                    credential: row.map(|row| row.id.clone()),
                    url: connection.url.clone(),
                    service,
                })
            })
            .collect()
    }

    pub(super) fn id(&self) -> &str {
        &self.service.id
    }

    pub(super) fn account_line(&self) -> &str {
        self.account.as_deref().unwrap_or(&self.service.name)
    }

    fn same_line(&self, other: &Self) -> bool {
        self.credential == other.credential
            && self.url == other.url
            && self.account == other.account
            && self.service.same_line(&other.service)
    }

    pub(super) fn button(self, s: &App, pane: u64, package: &Package) -> El {
        let label = services::rules_label(&self.service, self.account.as_deref());
        // A held pointer must not land on the replacement account, even
        // if the connection id stayed the same.
        let from = format!(
            "catalog-{pane}-connection-rules-{:?}",
            (
                &package.name,
                self.id(),
                &self.credential,
                &self.url,
                &label
            )
        );
        let package = package.name.clone();
        crate::panes::catalog::command(
            &s.palette,
            RULES_AND_HISTORY,
            Weight::Plain,
            Size::Compact,
            true,
        )
        .key(from.clone())
        .label(label)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let Some(Pick::Package(picked)) = &s.windows.get(tx.window_key()).panes.catalog.pick
            else {
                return;
            };
            if picked != &package {
                return;
            }
            let still_listed = s
                .data
                .cloud_catalog
                .packages
                .iter()
                .flatten()
                .find(|listed| listed.name == package)
                .is_some_and(|listed| {
                    Self::for_package(s, listed)
                        .iter()
                        .any(|now| self.same_line(now))
                });
            if still_listed {
                services::open_rules(s, &self.service, from.clone(), tx);
            }
        })
    }
}

/// Keeps the existing state lines in place when there is no button. In a
/// narrow pane the button goes below them without narrowing their text.
pub(super) fn line(pane: u64, words: El, button: Option<El>) -> El {
    let Some(button) = button else {
        return words;
    };
    let narrow = crate::panes::room(pane)
        .is_some_and(|[width, _]| width - 2. * crate::panes::GUTTER < CATALOG_CONNECTION_ROW);
    if narrow {
        col()
            .w_full()
            .min_w(0.)
            .items_start()
            .gap(S8)
            .child(words)
            .child(button)
    } else {
        row()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .center_y()
            .justify_between()
            .child(words.grow(1.).min_w(0.).shrink())
            .child(button)
    }
}
