//! Criterion benchmark of the alpha-beta search on a set of positions.

use std::hint::black_box;

use chess::alpha_beta_searcher::SearchContext;
use chess::board::Board;
use chess::board::castle_rights::CastleRights;
use chess::board::color::Color;
use chess::board::piece::Piece;
use chess::chess_position;
use chess::chess_search::search_best_move;
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};

fn benchmark_positions() -> Vec<(String, Board)> {
    vec![
        // Position that tests tactical play
        (
            "tactical".to_string(),
            chess_position! {
                ....r..k
                ....q...
                ........
                ........
                ........
                ........
                .....PPP
                R.....K.
            },
        ),
        // Position that tests quiet positional play
        (
            "positional".to_string(),
            chess_position! {
                ........
                pp...ppp
                ....p...
                ...p....
                ...P....
                ........
                PPP..PPP
                ........
            },
        ),
        // Complex middlegame position
        (
            "middlegame".to_string(),
            chess_position! {
                r..q.rk.
                ppp..ppp
                ..n.....
                ....p...
                ....P...
                ........
                PPP..PPP
                R..Q.RK.
            },
        ),
    ]
}

fn alpha_beta_benchmark(c: &mut Criterion) {
    let mut group = c.benchmark_group("Alpha-Beta Search");

    // Test different search depths
    for depth in [4, 5] {
        // Test each position
        for (name, mut initial_board) in benchmark_positions() {
            initial_board.lose_castle_rights(CastleRights::all());
            group.bench_with_input(
                BenchmarkId::new(format!("{}_depth_{}", name, depth), depth),
                &depth,
                |b, &depth| {
                    b.iter_batched(
                        || {
                            // Setup for each iteration
                            let board = initial_board.clone();
                            let context = SearchContext::new(depth);
                            (board, context)
                        },
                        |(mut board, mut context)| {
                            // The actual search
                            black_box(search_best_move(&mut context, &mut board).unwrap())
                        },
                        criterion::BatchSize::LargeInput,
                    )
                },
            );
        }
    }

    group.finish();
}

criterion_group!(benches, alpha_beta_benchmark);
criterion_main!(benches);
