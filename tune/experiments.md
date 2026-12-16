# Experiment Backlog

The ideas for the Elo hill-climb, in order of priority. Each idea gets its own branch
(`exp/<name>`), passes the gates (`make test`, `make perft-suite`, `make lint`, a new bench
count), and plays an SPRT against `main` with `make sprt CAND=exp/<name>`. A correctness fix uses
the bounds `--elo0 -10 --elo1 0`. Other changes use the default bounds `[0, 10]`. `ledger.tsv` has the
results. Merge only when the SPRT accepts H1 and the candidate has 0 abnormal endings.

## Queue

The engine stays classical: a hand-written evaluation, no neural network. The Elo ranges are
typical results in other engines, not predictions.

| Idea | Branch | Status |
| --- | --- | --- |
| Time management: score drops, node share of the best move | | |
| Improving flag, smaller: only the RFP margin, with the static evaluation computed only where RFP needs it | | |
| Singular extensions, cheaper: an excluded-move search with the node's own pruning and LMR, a larger margin, and multi-cut | | |
| Correction history: correct the static evaluation by the error seen in similar positions (+10 to 30) | | |
| Tune the SEE pruning margins (60 per depth for quiet moves, 25 per depth squared for captures) with SPSA | | |
| Capture history: order captures by their history as well as MVV-LVA | | |
| ProbCut: prune when a shallow search of good captures beats beta by a margin | | |
| LMR: reduce more for moves with a bad history, less for killers | | |
| Rook and queen mobility, king attacks by all pieces (tune with Texel) | | |
| SPSA again after the search changes | | |

## Done

| Idea | Result |
| --- | --- |
| Quiescence search in minimax form (it was negamax) | +626 Elo |
| One UCI engine for the session, TT root store at the completed depth | +200 Elo |
| Symmetric evaluation (black PST index, mate constant) | +4.3 Elo, no regression |
| TT bound type from the original beta at minimizing nodes | -14.9 Elo, rejected |
| En passant capture of a checking pawn, and the hash fixes | +8.2 Elo, no regression |
| SEE: skip losing captures in the quiescence search | +36.9 Elo |
| Repetition detection in the search path | +14.5 Elo |
| Quiescence search in check: all evasions, no stand pat | -13.7 Elo, rejected |
| Mate scores: one convention, TT scores relative to the node | +1.5 Elo, no regression |
| Killer moves for quiet moves only | -22.8 Elo, rejected |
| Texel tuning of all evaluation weights (one weight table, L2 regularization) | +34.3 Elo |
| SPSA of 12 search constants (null move, LMP, RFP, LMR, razoring, aspiration) | +123.2 Elo |
| Move ordering keys computed once in `pick_next` (same bench) | +7.6% nodes/s, no match |
| SPSA round 2 of the 12 search constants | +17.5 Elo |
| Counter-move heuristic (counter-move first among quiet moves) | -0.1 Elo, rejected |
| Losing captures (SEE < 0) ordered after the quiet moves | -7.8 Elo, rejected |
| LMR: one ply less at PV nodes | -2.1 Elo, rejected |
| History malus and gravity | +62.6 Elo |
| Soft time limit scaled by best-move stability (140% to 70%) | -0.5 Elo, rejected |
| Continuation history (1 and 2 plies back), cleared at each search | -4.1 Elo, rejected |
| SEE pruning in the main search, depth 8 or less | +23.5 Elo |
| Keep the history between searches, clear it at `ucinewgame` | +12.4 Elo |
| Continuation history, kept between searches | -5.7 Elo, rejected |
| Improving flag: one more LMR ply when not improving, RFP margin 25% smaller when improving | -39.8 Elo, rejected |
| Singular extensions: each other move at half depth, margin 2 per ply, depth 8 or more | -25.2 Elo, rejected |

## Rating

`make gauntlet` plays a revision against Stockfish 17.1 at fixed `UCI_Elo` levels, at `8+0.08`.
Stockfish calibrates `UCI_Elo` at longer time controls, so use the numbers only to compare
revisions. `gauntlet.tsv` has all results.

| Date | Revision | Rating |
| --- | --- | --- |
| 2026-12-14 | main 4df1ff9 | 2291 +/- 32 |
| 2026-12-14 | main 56082c4 (Texel, SPSA) | 2414 +/- 25 |
| 2026-12-15 | main 317e2c7 (order keys, SPSA round 2) | 2439 +/- 25 |
