//! Move generation tests against published perft counts and against an independent rules oracle.
//!
//! The oracle is a small mailbox implementation of the chess rules. It reads and writes FEN, and
//! it shares no code with the engine. The tests compare these items at each node:
//!
//! - the set of legal moves,
//! - the position after each move (all 6 FEN fields, with the en passant square and the clocks),
//! - the incremental hash after each move, against the hash of the same position read from FEN,
//! - the position and the hash after the move is undone.

use std::collections::BTreeSet;

use crate::board::Board;
use crate::board::piece::Piece;
use crate::move_generator::MoveGenerator;

/// Standard perft: the number of leaf nodes at `depth`.
fn perft(move_generator: &MoveGenerator, board: &mut Board, depth: u8) -> u64 {
    let turn = board.turn();
    let moves = move_generator.generate_moves(board, turn);
    if depth <= 1 {
        return if depth == 0 { 1 } else { moves.len() as u64 };
    }
    let mut nodes = 0;
    for chess_move in &moves {
        chess_move.apply(board).expect("a generated move applies");
        board.toggle_turn();
        nodes += perft(move_generator, board, depth - 1);
        board.toggle_turn();
        chess_move.undo(board).expect("a generated move undoes");
    }
    nodes
}

fn board_from_fen(fen: &str) -> Board {
    fen.parse()
        .unwrap_or_else(|e| panic!("{fen} is a valid FEN: {e:?}"))
}

/// A position in the oracle: a mailbox board with index `rank * 8 + file` (a1 = 0).
#[derive(Clone)]
struct Oracle {
    squares: [Option<char>; 64],
    white_to_move: bool,
    /// Castling rights in the order K, Q, k, q.
    castling: [bool; 4],
    en_passant: Option<usize>,
    halfmove_clock: u32,
    fullmove_number: u32,
}

const KNIGHT_STEPS: [(i32, i32); 8] = [
    (1, 2),
    (2, 1),
    (2, -1),
    (1, -2),
    (-1, -2),
    (-2, -1),
    (-2, 1),
    (-1, 2),
];
const KING_STEPS: [(i32, i32); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];
const ROOK_DIRECTIONS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
const BISHOP_DIRECTIONS: [(i32, i32); 4] = [(1, 1), (-1, 1), (-1, -1), (1, -1)];

fn square_name(square: usize) -> String {
    let file = char::from(b'a' + (square % 8) as u8);
    let rank = char::from(b'1' + (square / 8) as u8);
    format!("{file}{rank}")
}

/// The square at `(file + df, rank + dr)`, if it is on the board.
fn offset(square: usize, df: i32, dr: i32) -> Option<usize> {
    let file = (square % 8) as i32 + df;
    let rank = (square / 8) as i32 + dr;
    ((0..8).contains(&file) && (0..8).contains(&rank)).then(|| (rank * 8 + file) as usize)
}

impl Oracle {
    /// The index of a square name such as `e4`.
    fn square_index(name: &str) -> usize {
        let bytes = name.as_bytes();
        usize::from(bytes[1] - b'1') * 8 + usize::from(bytes[0] - b'a')
    }

    fn from_fen(fen: &str) -> Self {
        let fields: Vec<&str> = fen.split_whitespace().collect();
        let mut squares = [None; 64];
        for (row, text) in fields[0].split('/').enumerate() {
            let rank = 7 - row;
            let mut file = 0;
            for c in text.chars() {
                if let Some(empty) = c.to_digit(10) {
                    file += empty as usize;
                } else {
                    squares[rank * 8 + file] = Some(c);
                    file += 1;
                }
            }
        }
        let en_passant = (fields[3] != "-").then(|| Self::square_index(fields[3]));
        Self {
            squares,
            white_to_move: fields[1] == "w",
            castling: ['K', 'Q', 'k', 'q'].map(|c| fields[2].contains(c)),
            en_passant,
            halfmove_clock: fields
                .get(4)
                .map_or(0, |f| f.parse().expect("a halfmove clock")),
            fullmove_number: fields
                .get(5)
                .map_or(1, |f| f.parse().expect("a fullmove number")),
        }
    }

    fn fen(&self) -> String {
        let mut placement = String::new();
        for rank in (0..8).rev() {
            let mut empty = 0;
            for file in 0..8 {
                match self.squares[rank * 8 + file] {
                    Some(c) => {
                        if empty > 0 {
                            placement.push_str(&empty.to_string());
                            empty = 0;
                        }
                        placement.push(c);
                    }
                    None => empty += 1,
                }
            }
            if empty > 0 {
                placement.push_str(&empty.to_string());
            }
            if rank > 0 {
                placement.push('/');
            }
        }
        let castling: String = ['K', 'Q', 'k', 'q']
            .iter()
            .zip(self.castling)
            .filter(|(_, on)| *on)
            .map(|(c, _)| *c)
            .collect();
        format!(
            "{placement} {} {} {} {} {}",
            if self.white_to_move { "w" } else { "b" },
            if castling.is_empty() {
                "-".to_string()
            } else {
                castling
            },
            self.en_passant.map_or("-".to_string(), square_name),
            self.halfmove_clock,
            self.fullmove_number,
        )
    }

    fn is_own(&self, square: usize, white: bool) -> bool {
        self.squares[square].is_some_and(|c| c.is_ascii_uppercase() == white)
    }

    /// Whether a piece of the given color attacks `square`.
    fn attacked(&self, square: usize, by_white: bool) -> bool {
        let piece_at = |sq: Option<usize>, kinds: &[char]| {
            sq.and_then(|s| self.squares[s]).is_some_and(|c| {
                c.is_ascii_uppercase() == by_white && kinds.contains(&c.to_ascii_lowercase())
            })
        };
        // A white pawn attacks from one rank below, a black pawn from one rank above.
        let pawn_rank = if by_white { -1 } else { 1 };
        if piece_at(offset(square, -1, pawn_rank), &['p'])
            || piece_at(offset(square, 1, pawn_rank), &['p'])
        {
            return true;
        }
        if KNIGHT_STEPS
            .iter()
            .any(|&(df, dr)| piece_at(offset(square, df, dr), &['n']))
        {
            return true;
        }
        if KING_STEPS
            .iter()
            .any(|&(df, dr)| piece_at(offset(square, df, dr), &['k']))
        {
            return true;
        }
        let ray_hits = |directions: &[(i32, i32)], kinds: &[char]| {
            directions.iter().any(|&(df, dr)| {
                let mut current = offset(square, df, dr);
                while let Some(sq) = current {
                    if self.squares[sq].is_some() {
                        return piece_at(Some(sq), kinds);
                    }
                    current = offset(sq, df, dr);
                }
                false
            })
        };
        ray_hits(&ROOK_DIRECTIONS, &['r', 'q']) || ray_hits(&BISHOP_DIRECTIONS, &['b', 'q'])
    }

    /// The position after a pseudo-legal move. `promotion` is a lowercase piece letter.
    fn make(&self, from: usize, to: usize, promotion: Option<char>) -> Self {
        let mut next = self.clone();
        let piece = self.squares[from].expect("a piece on the from square");
        let white = piece.is_ascii_uppercase();
        let kind = piece.to_ascii_lowercase();
        let is_capture = self.squares[to].is_some() || (kind == 'p' && Some(to) == self.en_passant);
        next.halfmove_clock = if kind == 'p' || is_capture {
            0
        } else {
            self.halfmove_clock + 1
        };
        if !white {
            next.fullmove_number += 1;
        }
        next.squares[from] = None;
        if kind == 'p' && Some(to) == self.en_passant {
            // The captured pawn is on the to file, on the rank of the from square.
            next.squares[(from / 8) * 8 + to % 8] = None;
        }
        if kind == 'k' && from.abs_diff(to) == 2 {
            let (rook_from, rook_to) = if to > from {
                (from + 3, from + 1)
            } else {
                (from - 4, from - 1)
            };
            next.squares[rook_to] = next.squares[rook_from].take();
        }
        next.squares[to] = Some(match promotion {
            Some(p) if white => p.to_ascii_uppercase(),
            Some(p) => p,
            None => piece,
        });
        if kind == 'k' {
            let base = if white { 0 } else { 2 };
            next.castling[base] = false;
            next.castling[base + 1] = false;
        }
        for (square, right) in [(7, 0), (0, 1), (63, 2), (56, 3)] {
            if from == square || to == square {
                next.castling[right] = false;
            }
        }
        next.en_passant = (kind == 'p' && from.abs_diff(to) == 16).then(|| (from + to) / 2);
        next.white_to_move = !self.white_to_move;
        next
    }

    /// All legal moves in UCI notation, each with the position after it.
    fn legal_moves(&self) -> Vec<(String, Oracle)> {
        let white = self.white_to_move;
        let mut candidates: Vec<(usize, usize, Option<char>)> = Vec::new();
        for from in 0..64 {
            let Some(piece) = self.squares[from].filter(|c| c.is_ascii_uppercase() == white) else {
                continue;
            };
            let mut add_steps = |steps: &[(i32, i32)], slide: bool| {
                for &(df, dr) in steps {
                    let mut current = offset(from, df, dr);
                    while let Some(to) = current {
                        if self.is_own(to, white) {
                            break;
                        }
                        candidates.push((from, to, None));
                        if self.squares[to].is_some() || !slide {
                            break;
                        }
                        current = offset(to, df, dr);
                    }
                }
            };
            match piece.to_ascii_lowercase() {
                'n' => add_steps(&KNIGHT_STEPS, false),
                'k' => add_steps(&KING_STEPS, false),
                'b' => add_steps(&BISHOP_DIRECTIONS, true),
                'r' => add_steps(&ROOK_DIRECTIONS, true),
                'q' => {
                    add_steps(&BISHOP_DIRECTIONS, true);
                    add_steps(&ROOK_DIRECTIONS, true);
                }
                'p' => {
                    let forward = if white { 1 } else { -1 };
                    let start_rank = if white { 1 } else { 6 };
                    let last_rank = if white { 7 } else { 0 };
                    let mut pawn_targets = Vec::new();
                    if let Some(one) =
                        offset(from, 0, forward).filter(|&s| self.squares[s].is_none())
                    {
                        pawn_targets.push(one);
                        if from / 8 == start_rank
                            && let Some(two) =
                                offset(from, 0, 2 * forward).filter(|&s| self.squares[s].is_none())
                        {
                            pawn_targets.push(two);
                        }
                    }
                    for df in [-1, 1] {
                        if let Some(to) = offset(from, df, forward) {
                            let enemy = self.squares[to].is_some() && !self.is_own(to, white);
                            if enemy || Some(to) == self.en_passant {
                                pawn_targets.push(to);
                            }
                        }
                    }
                    for to in pawn_targets {
                        if to / 8 == last_rank {
                            for p in ['q', 'r', 'b', 'n'] {
                                candidates.push((from, to, Some(p)));
                            }
                        } else {
                            candidates.push((from, to, None));
                        }
                    }
                }
                other => panic!("unknown piece {other}"),
            }
        }
        // Castling: the king and the squares it crosses must not be attacked.
        let (king_square, rights, rank_base) = if white {
            (4, [0, 1], 0)
        } else {
            (60, [2, 3], 56)
        };
        let king = if white { 'K' } else { 'k' };
        let rook = if white { 'R' } else { 'r' };
        if self.squares[king_square] == Some(king) && !self.attacked(king_square, !white) {
            let empty =
                |files: &[usize]| files.iter().all(|f| self.squares[rank_base + f].is_none());
            let safe =
                |files: &[usize]| files.iter().all(|f| !self.attacked(rank_base + f, !white));
            if self.castling[rights[0]]
                && self.squares[rank_base + 7] == Some(rook)
                && empty(&[5, 6])
                && safe(&[5, 6])
            {
                candidates.push((king_square, rank_base + 6, None));
            }
            if self.castling[rights[1]]
                && self.squares[rank_base] == Some(rook)
                && empty(&[1, 2, 3])
                && safe(&[2, 3])
            {
                candidates.push((king_square, rank_base + 2, None));
            }
        }
        candidates
            .into_iter()
            .filter_map(|(from, to, promotion)| {
                let next = self.make(from, to, promotion);
                let own_king = if white { 'K' } else { 'k' };
                let king_at = (0..64).find(|&s| next.squares[s] == Some(own_king));
                let legal = king_at.is_none_or(|k| !next.attacked(k, !white));
                legal.then(|| {
                    let suffix = promotion.map(String::from).unwrap_or_default();
                    (
                        format!("{}{}{suffix}", square_name(from), square_name(to)),
                        next,
                    )
                })
            })
            .collect()
    }
}

/// Compares the engine with the oracle at this node, and at each node below it to `depth`.
/// Returns the number of leaf nodes.
fn check_tree(move_generator: &MoveGenerator, board: &mut Board, depth: u8) -> u64 {
    let fen = board.to_fen();
    let hash = board.current_position_hash();
    let oracle = Oracle::from_fen(&fen);
    let oracle_moves = oracle.legal_moves();
    let turn = board.turn();
    let engine_moves = move_generator.generate_moves(board, turn);

    let engine_set: BTreeSet<String> = engine_moves.iter().map(|m| m.to_uci()).collect();
    let oracle_set: BTreeSet<String> = oracle_moves.iter().map(|(uci, _)| uci.clone()).collect();
    assert_eq!(
        engine_moves.len(),
        engine_set.len(),
        "{fen}: duplicate moves"
    );
    assert!(
        engine_set == oracle_set,
        "{fen}: legal moves differ\n  only engine: {:?}\n  only oracle: {:?}",
        engine_set.difference(&oracle_set).collect::<Vec<_>>(),
        oracle_set.difference(&engine_set).collect::<Vec<_>>(),
    );
    // The quiescence search uses the tactical moves: legal captures (with en passant) and
    // promotions. Each one must be legal, and each legal capture must be there.
    let tactical: BTreeSet<String> = move_generator
        .generate_tactical_moves(board, turn)
        .iter()
        .map(|m| m.to_uci())
        .collect();
    assert!(
        tactical.is_subset(&engine_set),
        "{fen}: illegal tactical moves {:?}",
        tactical.difference(&engine_set).collect::<Vec<_>>()
    );
    for (uci, _) in &oracle_moves {
        let to = Oracle::square_index(&uci[2..4]);
        let from = Oracle::square_index(&uci[0..2]);
        let is_pawn = oracle.squares[from].is_some_and(|c| c.eq_ignore_ascii_case(&'p'));
        let is_capture = oracle.squares[to].is_some() || (is_pawn && Some(to) == oracle.en_passant);
        assert!(
            !is_capture || tactical.contains(uci),
            "{fen}: capture {uci} is not tactical"
        );
    }
    if depth == 0 {
        return 1;
    }

    let mut nodes = 0;
    for chess_move in &engine_moves {
        let uci = chess_move.to_uci();
        let expected = &oracle_moves
            .iter()
            .find(|(m, _)| *m == uci)
            .expect("same move set")
            .1;
        chess_move.apply(board).expect("a generated move applies");
        board.toggle_turn();

        let after = board.to_fen();
        assert_eq!(after, expected.fen(), "{fen}: position after {uci}");
        assert_eq!(
            board.current_position_hash(),
            board_from_fen(&after).current_position_hash(),
            "{fen}: incremental hash after {uci} differs from the hash of {after}"
        );
        nodes += check_tree(move_generator, board, depth - 1);

        board.toggle_turn();
        chess_move.undo(board).expect("a generated move undoes");
        assert_eq!(board.to_fen(), fen, "position after undo of {uci}");
        assert_eq!(
            board.current_position_hash(),
            hash,
            "{fen}: hash after undo of {uci}"
        );
    }
    nodes
}

/// Standard perft test positions, with published counts. The en passant positions come from the
/// well-known suite of tricky perft positions.
const REFERENCE: &[(&str, &[u64])] = &[
    (
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        &[20, 400, 8902, 197_281, 4_865_609],
    ),
    (
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        &[48, 2039, 97_862, 4_085_603],
    ),
    (
        "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        &[14, 191, 2812, 43_238, 674_624, 11_030_083],
    ),
    (
        "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
        &[6, 264, 9467, 422_333, 15_833_292],
    ),
    (
        "r2q1rk1/pP1p2pp/Q4n2/bbp1p3/Np6/1B3NBn/pPPP1PPP/R3K2R b KQ - 0 1",
        &[6, 264, 9467, 422_333, 15_833_292],
    ),
    (
        "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
        &[44, 1486, 62_379, 2_103_487],
    ),
    (
        "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
        &[46, 2079, 89_890, 3_894_594],
    ),
];

/// Tricky positions with one published count each: (FEN, depth, nodes).
const TRICKY: &[(&str, u8, u64)] = &[
    // An en passant capture that would expose the king along the rank.
    ("3k4/3p4/8/K1P4r/8/8/8/8 b - - 0 1", 6, 1_134_888),
    ("8/8/4k3/8/2p5/8/B2P2K1/8 w - - 0 1", 6, 1_015_133),
    // An en passant capture that gives check.
    ("8/8/1k6/2b5/2pP4/8/5K2/8 b - d3 0 1", 6, 1_440_467),
    ("5k2/8/8/8/8/8/8/4K2R w K - 0 1", 6, 661_072),
    ("3k4/8/8/8/8/8/8/R3K3 w Q - 0 1", 6, 803_711),
    ("r3k2r/1b4bq/8/8/8/8/7B/R3K2R w KQkq - 0 1", 4, 1_274_206),
    ("r3k2r/8/3Q4/8/8/5q2/8/R3K2R b KQkq - 0 1", 4, 1_720_476),
    ("2K2r2/4P3/8/8/8/8/8/3k4 w - - 0 1", 6, 3_821_001),
    ("8/8/1P2K3/8/2n5/1q6/8/5k2 b - - 0 1", 5, 1_004_658),
    ("4k3/1P6/8/8/8/8/K7/8 w - - 0 1", 6, 217_342),
    ("8/P1k5/K7/8/8/8/8/8 w - - 0 1", 6, 92_683),
    ("K1k5/8/P7/8/8/8/8/8 w - - 0 1", 6, 2217),
    ("8/k1P5/8/1K6/8/8/8/8 w - - 0 1", 7, 567_584),
    ("8/8/2k5/5q2/5n2/8/5K2/8 b - - 0 1", 4, 23_527),
];

/// Positions from engine matches where the only legal move is an en passant capture of the pawn
/// that gives check. The engine found no move in them, and lost on time.
const EN_PASSANT_EVASIONS: &[(&str, &str)] = &[
    ("5Q2/3R4/8/3Bk3/1p3Pp1/2P5/8/2K5 b - f3 0 46", "g4f3"),
    ("8/7R/8/4BBk1/4PPp1/6P1/4K2P/8 b - f3 0 48", "g4f3"),
    ("8/1p5k/3N1p2/6pP/7K/1PQ2P2/p6P/5bq1 w - g6 0 50", "h5g6"),
    ("5QQ1/8/3P1p2/7k/2p3Pp/4P2P/8/6K1 b - g3 0 78", "h4g3"),
];

#[test]
fn test_en_passant_capture_of_checking_pawn_is_legal() {
    let move_generator = MoveGenerator::default();
    for &(fen, expected) in EN_PASSANT_EVASIONS {
        let mut board = board_from_fen(fen);
        let turn = board.turn();
        let moves: Vec<String> = move_generator
            .generate_moves(&mut board, turn)
            .iter()
            .map(|m| m.to_uci())
            .collect();
        assert!(
            moves.contains(&expected.to_string()),
            "{fen}: {expected} missing from {moves:?}"
        );
        let tactical: Vec<String> = move_generator
            .generate_tactical_moves(&mut board, turn)
            .iter()
            .map(|m| m.to_uci())
            .collect();
        assert!(
            tactical.contains(&expected.to_string()),
            "{fen}: {expected} is a tactical move"
        );
        check_tree(&move_generator, &mut board, 3);
    }
}

#[test]
fn test_en_passant_capture_that_exposes_the_king_is_illegal() {
    // In each position, an en passant capture removes 2 pawns from a line to a king. The oracle
    // decides which captures are legal.
    let move_generator = MoveGenerator::default();
    for fen in [
        // dxc6 exposes the king on a5 to the rook on h5. bxc6 is legal.
        "8/8/8/KPpP3r/8/8/8/3k4 w - c6 0 1",
        // dxe3 exposes the white king on h4 to the rook: it gives check.
        "8/8/3k4/8/r2pP2K/8/8/8 b - e3 0 1",
        // dxe3 exposes the king on a4 to the queen on h4.
        "8/8/8/8/k2pP2Q/8/8/4K3 b - e3 0 1",
        // dxc6 exposes the king on a5 to the rook on h5.
        "8/2n5/8/K1pP3r/8/8/8/3k4 w - c6 0 1",
        // The pawn on c5 gives check. bxc6 captures it, but exposes the king on d4 to the bishop
        // on a7.
        "8/b7/8/1Pp5/3K4/8/8/k7 w - c6 0 1",
    ] {
        let mut board = board_from_fen(fen);
        check_tree(&move_generator, &mut board, 3);
    }
}

#[test]
fn test_perft_reference_positions_shallow() {
    let move_generator = MoveGenerator::default();
    for &(fen, counts) in REFERENCE {
        let mut board = board_from_fen(fen);
        for (depth, &expected) in (1..=3).zip(counts) {
            assert_eq!(
                perft(&move_generator, &mut board, depth),
                expected,
                "{fen} depth {depth}"
            );
        }
    }
}

#[test]
fn test_engine_matches_oracle_on_reference_positions() {
    let move_generator = MoveGenerator::default();
    for &(fen, _) in REFERENCE {
        check_tree(&move_generator, &mut board_from_fen(fen), 2);
    }
    for &(fen, _, _) in TRICKY {
        check_tree(&move_generator, &mut board_from_fen(fen), 2);
    }
}

/// Plays random games that prefer double pawn pushes and en passant captures, so that many
/// positions have an en passant square. Checks each node against the oracle to depth 1, and
/// returns the number of nodes with an en passant square.
fn check_random_games(games: usize, plies: usize, seed: u64) -> usize {
    let move_generator = MoveGenerator::default();
    let mut rng = fastrand::Rng::with_seed(seed);
    let mut en_passant_nodes = 0;
    for _ in 0..games {
        let mut board = Board::default();
        for _ in 0..plies {
            check_tree(&move_generator, &mut board, 1);
            if board.peek_en_passant_target().is_some() {
                en_passant_nodes += 1;
            }
            let turn = board.turn();
            let moves = move_generator.generate_moves(&mut board, turn);
            if moves.is_empty() {
                break;
            }
            let pawn_moves: Vec<_> = moves
                .iter()
                .filter(|m| {
                    let uci = m.to_uci();
                    let bytes = uci.as_bytes();
                    let is_pawn = board
                        .get(m.from_square())
                        .is_some_and(|(piece, _)| piece == Piece::Pawn);
                    is_pawn && (bytes[1].abs_diff(bytes[3]) == 2 || bytes[0] != bytes[2])
                })
                .collect();
            let chosen = if !pawn_moves.is_empty() && rng.bool() {
                pawn_moves[rng.usize(..pawn_moves.len())]
            } else {
                &moves[rng.usize(..moves.len())]
            };
            chosen.apply(&mut board).expect("a generated move applies");
            board.toggle_turn();
        }
    }
    en_passant_nodes
}

#[test]
fn test_engine_matches_oracle_in_random_games() {
    let en_passant_nodes = check_random_games(16, 100, 0xE7_9A55);
    assert!(
        en_passant_nodes > 50,
        "only {en_passant_nodes} nodes had an en passant square"
    );
}

/// Full published counts, and a deeper oracle comparison. Slow in a debug build: run with
/// `cargo test --release perft_tests -- --ignored`.
#[test]
#[ignore = "slow; run in release"]
fn test_perft_reference_positions_deep() {
    let move_generator = MoveGenerator::default();
    for &(fen, counts) in REFERENCE {
        let mut board = board_from_fen(fen);
        for (depth, &expected) in (1..).zip(counts) {
            assert_eq!(
                perft(&move_generator, &mut board, depth),
                expected,
                "{fen} depth {depth}"
            );
        }
    }
    for &(fen, depth, expected) in TRICKY {
        let mut board = board_from_fen(fen);
        assert_eq!(
            perft(&move_generator, &mut board, depth),
            expected,
            "{fen} depth {depth}"
        );
    }
    for &(fen, _) in REFERENCE {
        check_tree(&move_generator, &mut board_from_fen(fen), 3);
    }
    for &(fen, _, _) in TRICKY {
        check_tree(&move_generator, &mut board_from_fen(fen), 4);
    }
    let en_passant_nodes = check_random_games(2000, 120, 0x5EED);
    assert!(
        en_passant_nodes > 5000,
        "only {en_passant_nodes} nodes had an en passant square"
    );
    for &(fen, _) in EN_PASSANT_EVASIONS {
        check_tree(&move_generator, &mut board_from_fen(fen), 4);
    }
}

#[test]
fn test_oracle_agrees_with_published_counts() {
    fn oracle_perft(position: &Oracle, depth: u8) -> u64 {
        let moves = position.legal_moves();
        if depth == 1 {
            return moves.len() as u64;
        }
        moves
            .iter()
            .map(|(_, next)| oracle_perft(next, depth - 1))
            .sum()
    }
    for &(fen, counts) in REFERENCE {
        for (depth, &expected) in (1..=2).zip(counts) {
            assert_eq!(
                oracle_perft(&Oracle::from_fen(fen), depth),
                expected,
                "{fen} depth {depth}"
            );
        }
    }
}
