use crate::keybindings::unbound;
pub fn overlapping(left: &str, right: &str) -> bool {
    left.split(',').any(|a| {
        !unbound(a)
            && right
                .split(',')
                .any(|b| a.trim().eq_ignore_ascii_case(b.trim()))
    })
}

// Only replace an explicitly conflicting team PTT in this one YAML mapping.
pub fn voice_text(text: &str, menu: &str) -> Result<String, String> {
    let mut voice = false;
    let mut data = false;
    let mut result = String::new();
    let mut seen = false;
    for line in text.split_inclusive('\n') {
        let trim = line.trim_start_matches('\u{feff}').trim_end();
        let key = trim.trim_start();
        let indent = trim.len() - key.len();
        if !key.is_empty() && !key.starts_with('#') {
            if indent == 0 {
                voice = key == "lol-premade-voice:";
                data = false;
            }
            if voice && indent == 4 {
                data = key == "data:";
            }
            if voice && data && indent == 8 {
                if let Some(raw) = key.strip_prefix("pushToTalkTeamKey:") {
                    if seen {
                        return Err("独立语音设置存在重复字段，未修改".into());
                    }
                    seen = true;
                    let value = raw.trim().trim_matches(['"', '\'']);
                    if overlapping(value, menu) {
                        result.push_str(&line.replacen(value, "[<Unbound>]", 1));
                        continue;
                    }
                    if !value.is_empty() && !value.starts_with('[') {
                        return Err("独立队伍语音格式无法识别，未修改".into());
                    }
                }
            }
        }
        result.push_str(line);
    }
    if !seen {
        return Err("未找到独立队伍语音键".into());
    }
    Ok(result)
}
