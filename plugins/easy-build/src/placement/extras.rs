//! Apply saved background and color properties to confirmed furniture.
use super::*;

fn integer(row: &Value, key: &str) -> Result<i32, String> {
    row[key]
        .as_str()
        .and_then(|v| v.parse().ok())
        .or_else(|| row[key].as_i64().and_then(|n| i32::try_from(n).ok()))
        .ok_or_else(|| format!("Invalid {key} value in furniture data."))
}

pub(super) fn advertisement(row: &Value) -> Result<Vec<String>, String> {
    let url = row["imageUrl"]
        .as_str()
        .ok_or("Missing background image URL.")?;
    let url = url
        .strip_prefix("http://")
        .map_or_else(|| url.to_string(), |path| format!("https://{path}"));
    if !url.is_empty() {
        let host = url
            .strip_prefix("https://")
            .and_then(|s| s.split(['/', '?', '#']).next())
            .ok_or("Background images require an HTTPS URL.")?;
        if host.is_empty()
            || host.contains('@')
            || url.len() > 4096
            || url.contains('\\')
            || url.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err("Invalid background image URL.".into());
        }
    }
    let mut fields = vec!["imageUrl".to_string(), url];
    for key in ["offsetX", "offsetY", "offsetZ"] {
        let n = if row.get(key).is_none() {
            0
        } else {
            integer(row, key)?
        };
        fields.extend([key.to_string(), n.to_string()]);
    }
    Ok(fields)
}

/// Preview and live placement read the same color, including explicit white.
pub(crate) fn saved_rgb(row: &Value) -> Result<crate::colors::Rgb, String> {
    let channel =
        |key| u8::try_from(integer(row, key)?).map_err(|_| format!("Invalid {key} channel."));
    Ok([channel("red")?, channel("green")?, channel("blue")?])
}

/// Never derive an operation, the target ID or a room-wide color scope
/// from auxiliary fields in the file. The target is the confirmed new item.
pub(crate) fn apply_extras(
    colors: &mut crate::colors::Colors,
    live: i32,
    class: &str,
    ad: Option<&Value>,
    color: Option<&Value>,
) -> Result<(), String> {
    if ad.is_none() && color.is_none() {
        return Ok(());
    }
    let actor = player()?;
    let f = Furniture
        .with_id(FurniId::from(live))
        .ok_or_else(|| format!("Missing room ID {live}."))?;
    if f.id.on_wall
        || f.id.number != live
        || !(f.owner_id == actor || (club_id(live) && Room.can_build()))
        || f.class.code != class
    {
        return Err(format!("Unexpected owner or type for room ID {live}."));
    }
    match (ad, color) {
        (Some(row), None) if class == "ads_background" => {
            let fields = advertisement(row)?;
            Outgoing::SetObjectData.send((live, fields));
        }
        (None, Some(row)) if class.contains("recolorable") => {
            colors.restore(&f, saved_rgb(row)?)?;
        }
        _ => return Err(format!("Unexpected background or color data for {class}.")),
    }
    Ok(())
}
