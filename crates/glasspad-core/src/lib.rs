pub mod discovery;
pub mod net;
pub mod protocol;
pub mod state;
pub mod vigem;

pub use discovery::detect_lan_ipv4;
pub use net::{ClientAddr, NetConfig, NetHandle, RumblePacket, TransportKind};
pub use protocol::{InputPacket, ParseError, SequenceGuard, INPUT_MAGIC, INPUT_PACKET_LEN, RUMBLE_MAGIC, RUMBLE_PACKET_LEN};
pub use state::{Button, GamepadState, ProfileMapping};
pub use vigem::{ControllerMode, VigemController, VigemError};
