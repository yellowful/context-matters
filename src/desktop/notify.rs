use context_matters::domain::SourceKind;

pub fn send_compact_alert(
    source: SourceKind,
    thread_title: &str,
    percent: f64,
    turns_left: Option<u32>,
) {
    #[cfg(target_os = "macos")]
    {
        let title = format!("Context Matters · {}", source.display_name());
        let subtitle = format!("接近 Compact 門檻 ({percent:.0}%)");
        let body = match turns_left {
            Some(0) => format!("「{thread_title}」已達警戒線，建議立即開啟新視窗繼續。"),
            Some(turns) => format!("「{thread_title}」約剩 {turns} 輪，建議開啟新視窗繼續。"),
            None => format!("「{thread_title}」Context 佔用偏高，建議開啟新視窗繼續。"),
        };

        let script = format!(
            "display notification \"{}\" with title \"{}\" subtitle \"{}\" sound name \"Submarine\"",
            escape_applescript(&body),
            escape_applescript(&title),
            escape_applescript(&subtitle),
        );

        std::thread::spawn(move || {
            let _ = std::process::Command::new("osascript")
                .args(["-e", &script])
                .output();
        });
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (source, thread_title, percent, turns_left);
    }
}

#[cfg(target_os = "macos")]
fn escape_applescript(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
}
