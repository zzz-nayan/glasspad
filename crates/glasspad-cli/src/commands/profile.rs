use std::fs;
use std::path::Path;

use glasspad_core::MappingProfile;

use crate::cli::{PresetKind, ProfileAction};

pub fn load_profile_or_preset(
    path: Option<&Path>,
    preset: PresetKind,
) -> Result<MappingProfile, String> {
    match path {
        Some(p) => {
            let text = fs::read_to_string(p)
                .map_err(|e| format!("failed to read profile `{}`: {e}", p.display()))?;
            MappingProfile::from_json(&text)
                .map_err(|e| format!("invalid profile JSON `{}`: {e}", p.display()))
        }
        None => Ok(preset.build()),
    }
}

pub fn execute(action: ProfileAction) -> Result<(), String> {
    match action {
        ProfileAction::Init { path, preset } => {
            let profile = preset.build();
            let json = profile
                .to_json()
                .map_err(|e| format!("failed to serialize profile: {e}"))?;
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create directory `{}`: {e}", parent.display()))?;
            }
            fs::write(&path, json)
                .map_err(|e| format!("failed to write `{}`: {e}", path.display()))?;
            println!("Wrote `{}` preset to {}", profile.name, path.display());
            Ok(())
        }
        ProfileAction::Validate { path } => {
            let profile = load_profile_or_preset(Some(&path), PresetKind::Default)?;
            println!("Valid MappingProfile (schema v{}):", profile.schema_version);
            println!("  Name          : {}", profile.name);
            println!(
                "  Left Stick    : inner={:.2}, outer={:.2}, curve={:?}",
                profile.left_stick.inner_deadzone,
                profile.left_stick.outer_deadzone,
                profile.left_stick.curve
            );
            println!(
                "  Right Stick   : inner={:.2}, outer={:.2}, curve={:?}",
                profile.right_stick.inner_deadzone,
                profile.right_stick.outer_deadzone,
                profile.right_stick.curve
            );
            println!("  Button Remaps : {}", profile.button_map.len());
            println!("  Chord Layers  : {}", profile.chords.len());
            Ok(())
        }
        ProfileAction::Presets => {
            println!("Built-in Mapping Presets:\n");
            println!("  default        - Balanced 8% radial deadzone, linear stick curves");
            println!("  nintendo-swap  - Swaps A/B (South<->East) and X/Y (West<->North) for Switch layouts");
            println!("  fps-tight      - Low deadzones (5%/4%), quadratic right-stick curve, hair triggers");
            Ok(())
        }
    }
}
