pub mod backend;
pub mod discovery;
pub mod engine;
pub mod input;
pub mod mapping;
pub mod net;
pub mod protocol;
pub mod security;

pub use backend::{
    create_backend, BackendCapabilities, BackendError, ControllerBackend, FeedbackEvent, TargetKind,
};
pub use discovery::{detect_lan_ipv4, DISCOVERY_PORT, DISCOVERY_QUERY};
pub use engine::{
    BackendFactory, CoreEngine, EngineError, EngineSnapshot, SecuritySnapshot, TargetPolicy,
};
pub use input::{CanonicalButton, CanonicalState, ImuSample, TouchSample};
pub use mapping::{
    ChordMapping, GyroActivation, GyroAimMode, GyroConfig, MappingProfile, ResponseCurve,
    StickConfig, TriggerConfig, PROFILE_SCHEMA_VERSION,
};
pub use net::{ClientAddr, NetConfig, NetEvent, NetHandle, TransportKind};
pub use protocol::{
    encode_auth_frame, encode_extra_buttons, encode_handshake, encode_imu, encode_rumble,
    encode_touchpad, ext_payload_len, parse_auth_frame, AuthControlMsg, ControlPacket, InputPacket,
    ParseError, SequenceGuard, WirePacket, EXT_KIND_AUTH, EXT_MAGIC, INPUT_MAGIC, INPUT_PACKET_LEN,
    MAX_AUTH_JSON_LEN, RUMBLE_MAGIC, RUMBLE_PACKET_LEN,
};
pub use security::{
    format_duration_human, now_unix_secs, parse_duration_str, sanitize_device_name,
    spake2_client_finish, spake2_client_start, validate_device_id, PairPollResolution,
    PairVerifyOutcome, PairingManager, PendingApproval, PendingApprovalInfo, SecurityError,
    SecurityMode, SessionCipher, TrustDuration, TrustStore, TrustedDevice, TrustedDeviceInfo,
    DIR_PC_TO_PHONE, DIR_PHONE_TO_PC, ENC_HEADER_LEN, ENC_MAGIC,
    MAX_PAIR_VERIFY_ATTEMPTS_PER_ID, PAIR_RATE_REFRESH_WINDOW,
};
