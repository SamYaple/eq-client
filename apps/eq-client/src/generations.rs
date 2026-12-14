//! Every decision this crate makes by generation, in one table.
//!
//! A generation is a server's dialect ([`GameDialect`]) or the official client an installation holds
//! ([`InstalledClient`]). Feature code
//! asks a named rule here and never names a generation itself, so a new
//! difference between generations is one more row and a new generation is
//! one more column. A source test in `eq-client-core` (`generations_tests.rs`)
//! holds every crate to that.
//!
//! `RoF2` is a placeholder: each of its answers without a read of its
//! program is absent or Titanium's, inferred (recording checklist 6.489).
use eq_client_assets::ui::InstalledClient;
use eq_client_core::GameDialect;

/// The rules for a server's dialect.
pub(crate) const fn dialect(dialect: GameDialect) -> &'static Dialect {
    match dialect {
        GameDialect::Titanium => &DIALECT_TITANIUM,
        GameDialect::EqMac => &DIALECT_EQMAC,
        GameDialect::Rof2 => &DIALECT_ROF2,
    }
}

/// The rules for an installed client.
pub(crate) const fn installed(client: InstalledClient) -> &'static Installed {
    match client {
        InstalledClient::Titanium => &INSTALLED_TITANIUM,
        InstalledClient::EqMac => &INSTALLED_EQMAC,
        InstalledClient::Rof2 => &INSTALLED_ROF2,
    }
}

/// The official client a dialect's players install.
pub(crate) const fn installed_client(dialect: GameDialect) -> InstalledClient {
    match dialect {
        GameDialect::Titanium => InstalledClient::Titanium,
        GameDialect::EqMac => InstalledClient::EqMac,
        GameDialect::Rof2 => InstalledClient::Rof2,
    }
}

/// What the login screen calls a client's installation.
pub(crate) const fn client_name(client: InstalledClient) -> &'static str {
    match client {
        InstalledClient::Titanium => "Titanium",
        InstalledClient::EqMac => "TAKP client",
        InstalledClient::Rof2 => "RoF2 client",
    }
}

/// What this crate decides by the server's dialect, one yes or no for each rule.
pub(crate) struct Dialect {
    /// The session trains languages with the minimum levels kept in the installed program
    /// (6.597): the Mac-era servers only.
    pub(crate) installed_language_levels: bool,
    /// The server type speaks Titanium's packets (P99 or stock `EQEmu`), so the session's
    /// Titanium-only start-up steps run. `RoF2` is refused before anything is sent.
    pub(crate) speaks_titanium: bool,
    /// Undecoded spawn-effect packets are traced: only Titanium's opcodes are known.
    pub(crate) traces_effect_gaps: bool,
}

/// Titanium's column.
const DIALECT_TITANIUM: Dialect = Dialect {
    installed_language_levels: false,
    speaks_titanium: true,
    traces_effect_gaps: true,
};

/// The Mac-era client's column.
const DIALECT_EQMAC: Dialect = Dialect {
    installed_language_levels: true,
    speaks_titanium: false,
    traces_effect_gaps: false,
};

/// `RoF2`'s column.
const DIALECT_ROF2: Dialect = Dialect {
    installed_language_levels: false,
    speaks_titanium: false,
    traces_effect_gaps: false,
};

/// What this crate decides by the installed client, one yes or no for each rule.
pub(crate) struct Installed {
    /// The viewer estimates the installed client's own resource use.
    pub(crate) estimates_resources: bool,
}

/// Titanium's column.
const INSTALLED_TITANIUM: Installed = Installed {
    estimates_resources: true,
};

/// The Mac-era client's column.
const INSTALLED_EQMAC: Installed = Installed {
    estimates_resources: false,
};

/// `RoF2`'s column.
const INSTALLED_ROF2: Installed = Installed {
    estimates_resources: false,
};
