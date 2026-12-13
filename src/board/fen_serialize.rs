//! FEN serialization: converts a Board to a FEN string.

use common::bitboard::Square;

use super::Board;

/// Converts a Board to FEN (Forsyth–Edwards Notation) string.
pub(super) fn to_fen(board: &Board) -> String {
    let mut fen = String::new();

    // 1. Piece placement
    for rank in (0..8).rev() {
        let mut empty_count = 0;
        for file in 0..8 {
            let square = Square::from_rank_file(rank, file);
            if let Some((piece, color)) = board.get(square) {
                if empty_count > 0 {
                    fen.push_str(&empty_count.to_string());
                    empty_count = 0;
                }
                fen.push(piece.to_fen_char(color));
            } else {
                empty_count += 1;
            }
        }
        if empty_count > 0 {
            fen.push_str(&empty_count.to_string());
        }
        if rank > 0 {
            fen.push('/');
        }
    }

    // 2. Active color
    fen.push(' ');
    fen.push(match board.turn() {
        super::color::Color::White => 'w',
        super::color::Color::Black => 'b',
    });

    // 3. Castling rights
    fen.push(' ');
    let castle_rights = board.peek_castle_rights();
    if castle_rights.is_empty() {
        fen.push('-');
    } else {
        use super::castle_rights::CastleRights;
        if castle_rights.contains(CastleRights::white_kingside()) {
            fen.push('K');
        }
        if castle_rights.contains(CastleRights::white_queenside()) {
            fen.push('Q');
        }
        if castle_rights.contains(CastleRights::black_kingside()) {
            fen.push('k');
        }
        if castle_rights.contains(CastleRights::black_queenside()) {
            fen.push('q');
        }
    }

    // 4. En passant target square
    fen.push(' ');
    if let Some(ep_square) = board.peek_en_passant_target() {
        fen.push_str(ep_square.to_algebraic());
    } else {
        fen.push('-');
    }

    // 5. Halfmove clock
    fen.push(' ');
    fen.push_str(&board.halfmove_clock().value().to_string());

    // 6. Fullmove number
    fen.push(' ');
    fen.push_str(&board.fullmove_clock().value().to_string());

    fen
}

/// Returns the FEN of the same position with the colors swapped: the ranks are reversed, the
/// pieces change color, and the side to move, the castling rights, and the en passant square
/// change to the other side. The evaluation of the result must be the negative of the
/// evaluation of the original position.
#[cfg(test)]
pub(super) fn mirror_fen(fen: &str) -> String {
    let swap_case = |c: char| {
        if c.is_ascii_uppercase() {
            c.to_ascii_lowercase()
        } else {
            c.to_ascii_uppercase()
        }
    };
    let parts: Vec<&str> = fen.split_whitespace().collect();
    let placement: Vec<String> = parts[0]
        .split('/')
        .rev()
        .map(|rank| rank.chars().map(swap_case).collect())
        .collect();
    let side = if parts[1] == "w" { "b" } else { "w" };
    let castling: String = if parts[2] == "-" {
        "-".to_string()
    } else {
        let swapped: String = parts[2].chars().map(swap_case).collect();
        ['K', 'Q', 'k', 'q']
            .iter()
            .filter(|c| swapped.contains(**c))
            .collect()
    };
    let en_passant = match parts[3] {
        "-" => "-".to_string(),
        square => {
            let (file, rank) = square.split_at(1);
            let rank = if rank == "3" { "6" } else { "3" };
            format!("{file}{rank}")
        }
    };
    format!(
        "{} {side} {castling} {en_passant} {} {}",
        placement.join("/"),
        parts[4],
        parts[5]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::fen::STARTING_POSITION_FEN;

    #[test]
    fn test_mirror_fen() {
        assert_eq!(
            mirror_fen("rnbqkbnr/pp1ppppp/8/2p5/4P3/8/PPPP1PPP/RNBQKBNR w Kq c6 0 2"),
            "rnbqkbnr/pppp1ppp/8/4p3/2P5/8/PP1PPPPP/RNBQKBNR b Qk c3 0 2"
        );
        let fen = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
        assert_eq!(mirror_fen(&mirror_fen(fen)), fen);
    }

    #[test]
    fn test_starting_position_fen() {
        let board = Board::default();
        let fen = to_fen(&board);
        assert_eq!(fen, STARTING_POSITION_FEN);
    }

    #[test]
    fn test_roundtrip() {
        let original_fen = "r1bqk2r/ppp2ppp/2n2n2/2bpp3/4P3/2PP1N2/PP1N1PPP/R1BQKB1R b KQkq - 0 6";
        let board: Board = original_fen.parse().unwrap();
        let serialized_fen = to_fen(&board);
        assert_eq!(serialized_fen, original_fen);
    }

    #[test]
    fn test_en_passant() {
        let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";
        let board: Board = fen.parse().unwrap();
        let serialized = to_fen(&board);
        assert_eq!(serialized, fen);
    }

    #[test]
    fn test_no_castle_rights() {
        let fen = "r3k2r/8/8/8/8/8/8/R3K2R w - - 0 1";
        let board: Board = fen.parse().unwrap();
        let serialized = to_fen(&board);
        assert_eq!(serialized, fen);
    }
}
