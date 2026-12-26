use rustman_core::domain::model::Scripts;
use rustman_store::Connection;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Tls {
    #[default]
    Auto,
    V12,
    V13,
}
#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum LayoutMode {
    #[default]
    Auto,
    Columns,
    Rows,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Network {
    pub seconds: u16,
    pub http1: bool,
    pub tls: Tls,
}
impl Default for Network {
    fn default() -> Self {
        Self {
            seconds: 30,
            http1: false,
            tls: Tls::Auto,
        }
    }
}
impl Network {
    pub fn timeout(self) -> Duration {
        Duration::from_secs(self.seconds.clamp(1, 300).into())
    }
    pub fn versions(self) -> &'static [&'static rustls::SupportedProtocolVersion] {
        use rustls::version::{TLS12, TLS13};
        static ONLY12: [&rustls::SupportedProtocolVersion; 1] = [&TLS12];
        static ONLY13: [&rustls::SupportedProtocolVersion; 1] = [&TLS13];
        match self.tls {
            Tls::Auto => rustls::DEFAULT_VERSIONS,
            Tls::V12 => &ONLY12,
            Tls::V13 => &ONLY13,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub split: u8,
    pub network: Network,
    pub layout: LayoutMode,
    pub font: u8,
    pub enabled: bool,
    pub pre: String,
    pub test: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            network: Default::default(),
            theme: Theme::default(),
            split: 50,
            layout: Default::default(),
            font: 14,
            enabled: false,
            pre: String::new(),
            test: String::new(),
        }
    }
}
impl Settings {
    pub fn scripts(&self) -> Scripts {
        if self.enabled {
            Scripts {
                pre_request: self.pre.clone(),
                test: self.test.clone(),
            }
        } else {
            Scripts::default()
        }
    }
    pub fn columns(&self, width: f32) -> bool {
        match self.layout {
            LayoutMode::Auto => width >= 890.,
            LayoutMode::Columns => width >= 760.,
            LayoutMode::Rows => false,
        }
    }
    pub fn load(db: &Connection) -> Result<Self, String> {
        db.execute("CREATE TABLE IF NOT EXISTS native_settings(id INTEGER PRIMARY KEY, value TEXT NOT NULL)",[]).map_err(|e|e.to_string())?;
        let raw: Option<String> = db
            .query_row(
                "SELECT (SELECT value FROM native_settings WHERE id=1)",
                [],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        let Some(raw) = raw else {
            return Ok(Self::default());
        };
        let mut s: Self = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        s.split = s.split.clamp(30, 70);
        s.font = s.font.clamp(12, 20);
        s.network.seconds = s.network.seconds.clamp(1, 300);
        Ok(s)
    }
    pub fn save(&self, db: &Connection) -> Result<(), String> {
        let raw = serde_json::to_string(self).map_err(|e| e.to_string())?;
        db.execute(
            "INSERT OR REPLACE INTO native_settings(id,value) VALUES(1,?1)",
            [raw],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Violet,
    Amber,
    Midnight,
    Nord,
    Dracula,
    Light,
}
