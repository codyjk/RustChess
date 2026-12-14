//! UCI response formatting for stdout

use std::fmt::Write;

/// Format UCI responses to send to stdout
pub struct UciResponseFormatter;

impl UciResponseFormatter {
    /// Format the 'uci' command response. Each item of `options` is one `option` line.
    pub fn format_uci_response(options: &[String]) -> String {
        let mut response = String::from("id name RustChess\nid author CJK\n");
        for option in options {
            writeln!(response, "{option}").unwrap();
        }
        response.push_str("uciok");
        response
    }

    /// Format an `option` line for an integer option.
    pub fn format_spin_option(
        name: &str,
        default: impl std::fmt::Display,
        min: impl std::fmt::Display,
        max: impl std::fmt::Display,
    ) -> String {
        format!("option name {name} type spin default {default} min {min} max {max}")
    }

    /// Format an `option` line for an on/off option.
    pub fn format_check_option(name: &str, default: bool) -> String {
        format!("option name {name} type check default {default}")
    }

    /// Format the 'isready' command response
    pub fn format_ready_response() -> String {
        "readyok".to_string()
    }

    /// Format the 'bestmove' response
    pub fn format_bestmove_response(best_move: &str) -> String {
        format!("bestmove {best_move}")
    }

    /// Format search info message
    pub fn format_info(
        depth: u8,
        nodes: usize,
        time_ms: u64,
        score_cp: Option<i16>,
        pv: Option<&str>,
    ) -> String {
        let mut info = format!("info depth {depth} nodes {nodes} time {time_ms}");

        if let Some(cp) = score_cp {
            write!(info, " score cp {cp}").unwrap();
        }

        if let Some(principal_variation) = pv {
            write!(info, " pv {principal_variation}").unwrap();
        }

        info
    }

    /// Format an `info string` line: free text for the GUI.
    pub fn format_info_string(message: &str) -> String {
        format!("info string {message}")
    }

    /// Format error message (not standard UCI, but useful for debugging)
    pub fn format_error(message: &str) -> String {
        format!("info string Error: {message}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_uci_response() {
        let options = [UciResponseFormatter::format_check_option("OwnBook", true)];
        let response = UciResponseFormatter::format_uci_response(&options);
        assert!(response.starts_with("id name RustChess\nid author"));
        assert!(response.ends_with("option name OwnBook type check default true\nuciok"));
    }

    #[test]
    fn test_format_spin_option() {
        assert_eq!(
            UciResponseFormatter::format_spin_option("Hash", 64, 1, 4096),
            "option name Hash type spin default 64 min 1 max 4096"
        );
    }

    #[test]
    fn test_format_ready_response() {
        assert_eq!(UciResponseFormatter::format_ready_response(), "readyok");
    }

    #[test]
    fn test_format_bestmove_response() {
        assert_eq!(
            UciResponseFormatter::format_bestmove_response("e2e4"),
            "bestmove e2e4"
        );
    }

    #[test]
    fn test_format_info() {
        let info = UciResponseFormatter::format_info(6, 123456, 1523, Some(32), Some("e2e4 e7e5"));
        assert!(info.contains("depth 6"));
        assert!(info.contains("nodes 123456"));
        assert!(info.contains("time 1523"));
        assert!(info.contains("score cp 32"));
        assert!(info.contains("pv e2e4 e7e5"));
    }

    #[test]
    fn test_format_info_without_score_and_pv() {
        let info = UciResponseFormatter::format_info(4, 1000, 500, None, None);
        assert_eq!(info, "info depth 4 nodes 1000 time 500");
    }
}
