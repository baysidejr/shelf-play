use serde::{Deserialize, Serialize};

/// How this computer gets to the internet. Only our own system looks after that here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WifiView {
    /// Whether a network cable works.
    pub wired: bool,
    /// Whether the computer has Wi-Fi at all.
    pub has_wifi: bool,
    /// The one in use comes first, then the strongest.
    pub networks: Vec<WifiNetwork>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WifiNetwork {
    pub name: String,
    /// From 0 to 100.
    pub strength: u8,
    pub connected: bool,
    /// Whether the computer connects to it by itself.
    pub known: bool,
    pub needs_password: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, tag = "task")]
pub enum AskWifi {
    /// A network that the computer knows needs no password again.
    Connect {
        name: String,
        password: Option<String>,
    },
    Forget {
        name: String,
    },
}

/// Controllers, headphones and the like without a cable. Reading it also looks for new ones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BluetoothView {
    /// Whether the computer has Bluetooth at all.
    pub has_bluetooth: bool,
    pub devices: Vec<BluetoothDevice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BluetoothDevice {
    pub address: String,
    pub name: String,
    pub paired: bool,
    pub connected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, tag = "task")]
pub enum AskBluetooth {
    /// Pairs it first if that is needed.
    Connect {
        address: String,
    },
    Forget {
        address: String,
    },
}

/// Where the sound goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SoundView {
    pub outputs: Vec<SoundOutput>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SoundOutput {
    pub id: String,
    pub name: String,
    pub in_use: bool,
    /// From 0 to 100, or more if something else made it louder.
    pub volume: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct AskSound {
    /// The output to use from now on.
    pub output: Option<String>,
    /// From 0 to 100.
    pub volume: Option<u16>,
}
