//! Static exchange evaluation (SEE): the material result of the captures on one square.
//!
//! Each side captures with its least valuable attacker, and may stop when a capture would lose
//! material. Sliding pieces behind other attackers join when the pieces in front leave (x-rays).
//! The result is from the point of view of the side that makes the first capture.

use std::sync::LazyLock;

use common::bitboard::{Bitboard, Square};

use crate::board::Board;
use crate::board::color::Color;
use crate::board::piece::Piece;
use crate::chess_move::chess_move::ChessMove;
use crate::evaluate::evaluation_tables::MATERIAL_VALUES;
use crate::move_generator::targets::Targets;

static SEE_TARGETS: LazyLock<Targets> = LazyLock::new(Targets::default);

/// The pieces from the least valuable to the most valuable.
const BY_VALUE: [Piece; 6] = [
    Piece::Pawn,
    Piece::Knight,
    Piece::Bishop,
    Piece::Rook,
    Piece::Queen,
    Piece::King,
];

fn value(piece: Piece) -> i32 {
    i32::from(MATERIAL_VALUES[piece as usize])
}

/// All pieces of both colors in `occupied` that attack `square`.
fn attackers_to(board: &Board, targets: &Targets, square: Square, occupied: Bitboard) -> Bitboard {
    let target = square.to_bitboard();
    let white = board.pieces(Color::White);
    let black = board.pieces(Color::Black);
    let both = |piece| white.locate(piece) | black.locate(piece);
    // A white pawn attacks from one rank below, a black pawn from one rank above.
    let white_pawns = (((target & !Bitboard::A_FILE) >> 9) | ((target & !Bitboard::H_FILE) >> 7))
        & white.locate(Piece::Pawn);
    let black_pawns = (((target & !Bitboard::A_FILE) << 7) | ((target & !Bitboard::H_FILE) << 9))
        & black.locate(Piece::Pawn);
    let diagonal = both(Piece::Bishop) | both(Piece::Queen);
    let straight = both(Piece::Rook) | both(Piece::Queen);
    (white_pawns
        | black_pawns
        | (targets.piece_attacks(square, Piece::Knight) & both(Piece::Knight))
        | (targets.piece_attacks(square, Piece::King) & both(Piece::King))
        | (targets.bishop_attacks(square, occupied) & diagonal)
        | (targets.rook_attacks(square, occupied) & straight))
        & occupied
}

/// The least valuable piece of `color` in `attackers`.
fn least_valuable(board: &Board, color: Color, attackers: Bitboard) -> Option<(Square, Piece)> {
    BY_VALUE.iter().find_map(|&piece| {
        let pieces = attackers & board.pieces(color).locate(piece);
        (!pieces.is_empty()).then(|| (Square::new(pieces.trailing_zeros() as u8), piece))
    })
}

/// The material that the move wins (positive) or loses (negative) if both sides capture on its
/// target square for as long as it helps them.
#[must_use]
pub fn see(board: &Board, chess_move: &ChessMove) -> i32 {
    let targets = &*SEE_TARGETS;
    let from = chess_move.from_square();
    let to = chess_move.to_square();
    let Some((mut attacker, color)) = board.get(from) else {
        return 0;
    };
    let mut occupied = board.occupied() ^ from.to_bitboard();
    // gain[n]: the material balance after n + 1 captures, for the side that made capture n + 1.
    let mut gain = [0i32; 32];
    gain[0] = match chess_move {
        ChessMove::EnPassant(_) => {
            // The captured pawn is beside the moving pawn, on the target file.
            let captured = Square::from_rank_file(from.rank(), to.file());
            occupied ^= captured.to_bitboard();
            value(Piece::Pawn)
        }
        _ => board.get(to).map_or(0, |(piece, _)| value(piece)),
    };
    if let ChessMove::PawnPromotion(promotion) = chess_move {
        let piece = promotion.promote_to_piece();
        gain[0] += value(piece) - value(Piece::Pawn);
        attacker = piece;
    }

    let mut side = color.opposite();
    let mut depth = 0;
    while depth + 1 < gain.len() {
        let attackers = attackers_to(board, targets, to, occupied);
        let Some((square, piece)) = least_valuable(board, side, attackers) else {
            break;
        };
        if piece == Piece::King {
            // The king may capture only if no enemy piece then attacks the square.
            let defenders = attackers_to(board, targets, to, occupied ^ square.to_bitboard())
                & board.pieces(side.opposite()).occupied();
            if !defenders.is_empty() {
                break;
            }
        }
        depth += 1;
        gain[depth] = value(attacker) - gain[depth - 1];
        occupied ^= square.to_bitboard();
        attacker = piece;
        side = side.opposite();
    }
    // Each side may stop capturing: it takes the better of stopping and going on.
    while depth > 0 {
        gain[depth - 1] = -(-gain[depth - 1]).max(gain[depth]);
        depth -= 1;
    }
    gain[0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::move_generator::MoveGenerator;

    fn see_of(fen: &str, uci: &str) -> i32 {
        let mut board: Board = fen.parse().unwrap();
        let turn = board.turn();
        let chess_move = MoveGenerator::default()
            .generate_moves(&mut board, turn)
            .into_iter()
            .find(|m| m.to_uci() == uci)
            .unwrap_or_else(|| panic!("{uci} is legal in {fen}"));
        see(&board, &chess_move)
    }

    #[test]
    fn test_undefended_pawn() {
        assert_eq!(
            see_of("1k1r4/1pp4p/p7/4p3/8/P5P1/1PP4P/2K1R3 w - - 0 1", "e1e5"),
            100
        );
    }

    #[test]
    fn test_knight_takes_defended_pawn_with_x_rays() {
        // Nxe5 Nxe5 Rxe5 Bxe5 Qxe5 Qxe5: white stops after Nxe5 Nxe5, and loses the knight for a
        // pawn.
        let fen = "1k1r3q/1ppn3p/p4b2/4p3/8/P2N2P1/1PP1R1BP/2K1Q3 w - - 0 1";
        assert_eq!(see_of(fen, "d3e5"), 100 - 320);
    }

    #[test]
    fn test_pawn_exchange_is_even() {
        assert_eq!(see_of("4k3/8/2p5/3p4/4P3/8/8/4K3 w - - 0 1", "e4d5"), 0);
    }

    #[test]
    fn test_queen_takes_defended_pawn() {
        assert_eq!(
            see_of("4k3/8/2p5/3p4/8/8/8/3QK3 w - - 0 1", "d1d5"),
            100 - 900
        );
    }

    #[test]
    fn test_king_recaptures_only_an_undefended_piece() {
        // Rxd7: the king on e8 takes back the rook.
        assert_eq!(
            see_of("4k3/3n4/8/8/8/8/8/3RK3 w - - 0 1", "d1d7"),
            320 - 500
        );
        // Rdxd7: the rook on d1 defends d7 through the rook on d2, so the king cannot take back.
        assert_eq!(see_of("4k3/3n4/8/8/8/8/3R4/3RK3 w - - 0 1", "d2d7"), 320);
    }

    #[test]
    fn test_en_passant_capture() {
        assert_eq!(see_of("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", "e5d6"), 100);
    }
}
