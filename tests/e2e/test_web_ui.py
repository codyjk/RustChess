"""Browser tests of the web UI: the player clicks and drags on the page, and the engine replies."""

from __future__ import annotations

import re
from typing import Any

from conftest import StartServer
from playwright.sync_api import Locator, Page, expect

# Long enough for a shallow engine move on a slow CI machine.
ENGINE_TIMEOUT_MS = 30_000
# The engine cannot complete this depth during a test, so it thinks until the player stops it.
ENDLESS_DEPTH = 60


def square(page: Page, name: str) -> Locator:
    """Returns the square with the given name, for example `e4`."""
    return page.locator(f'#board [data-square="{name}"]')


def moves(page: Page) -> Locator:
    """Returns the move numbers and moves in the move list, as one text."""
    return page.get_by_test_id("moves")


# The status when the engine is not thinking.
NOT_THINKING = re.compile(r"Your move\.|Checkmate|Stalemate|Draw")


def wait_for_player_turn(page: Page) -> None:
    """Waits until the engine finished its move."""
    expect(page.get_by_test_id("status")).to_have_text(NOT_THINKING, timeout=ENGINE_TIMEOUT_MS)


def click_move(page: Page, origin: str, target: str) -> None:
    """Makes a move with 2 clicks."""
    square(page, origin).click()
    expect(square(page, target)).to_have_class(re.compile(r"\btarget\b"))
    square(page, target).click()


def api_state(page: Page, url: str) -> dict[str, Any]:
    """Returns the game state from the server."""
    response = page.request.get(f"{url}api/state")
    assert response.ok
    state: dict[str, Any] = response.json()
    return state


def test_click_to_move_and_engine_reply(page: Page, start_server: StartServer) -> None:
    """The player moves with 2 clicks, and the engine replies."""
    server = start_server()
    page.goto(server.url)
    expect(page.get_by_test_id("status")).to_have_text("Your move.")
    expect(square(page, "e2")).to_have_attribute("data-piece", "wP")

    click_move(page, "e2", "e4")
    expect(square(page, "e4")).to_have_attribute("data-piece", "wP")
    wait_for_player_turn(page)
    state = api_state(page, server.url)
    assert len(state["history"]) == 2
    expect(moves(page)).to_contain_text("1.e4" + state["history"][1]["san"])
    expect(page.locator("#board")).to_have_attribute("data-version", str(state["version"]))


def test_drag_and_drop(page: Page, start_server: StartServer) -> None:
    """The player drags a knight to its target square."""
    server = start_server()
    page.goto(server.url)
    expect(page.get_by_test_id("status")).to_have_text("Your move.")

    origin = square(page, "g1").bounding_box()
    target = square(page, "f3").bounding_box()
    assert origin is not None
    assert target is not None
    page.mouse.move(origin["x"] + origin["width"] / 2, origin["y"] + origin["height"] / 2)
    page.mouse.down()
    page.mouse.move(target["x"] + target["width"] / 2, target["y"] + target["height"] / 2, steps=8)
    page.mouse.up()

    expect(square(page, "f3")).to_have_attribute("data-piece", "wN")
    expect(moves(page)).to_contain_text("Nf3")


def test_illegal_target_does_nothing(page: Page, start_server: StartServer) -> None:
    """A click on a square that is not a target makes no move."""
    server = start_server()
    page.goto(server.url)
    expect(page.get_by_test_id("status")).to_have_text("Your move.")
    square(page, "e2").click()
    square(page, "e5").click()
    expect(square(page, "e2")).to_have_attribute("data-piece", "wP")
    assert api_state(page, server.url)["history"] == []


def test_promotion_picker(page: Page, start_server: StartServer) -> None:
    """A promotion opens the picker, and the player selects a knight."""
    server = start_server(fen="8/4P3/8/8/8/k7/8/K7 w - - 0 1", depth=1)
    page.goto(server.url)
    expect(page.get_by_test_id("status")).to_have_text("Your move.")

    click_move(page, "e7", "e8")
    expect(page.get_by_test_id("promotion")).to_be_visible()
    page.get_by_test_id("promote-n").click()

    expect(square(page, "e8")).to_have_attribute("data-piece", "wN")
    expect(moves(page)).to_contain_text("e8=N")


def test_take_back(page: Page, start_server: StartServer) -> None:
    """Take back removes the player move and the engine reply."""
    server = start_server()
    page.goto(server.url)
    click_move(page, "d2", "d4")
    wait_for_player_turn(page)

    page.get_by_test_id("undo").click()
    expect(square(page, "d2")).to_have_attribute("data-piece", "wP")
    expect(square(page, "d4")).not_to_have_attribute("data-piece", re.compile(".*"))
    expect(moves(page)).to_have_text("")
    expect(page.get_by_test_id("undo")).to_be_disabled()


def test_reload_keeps_the_game(page: Page, start_server: StartServer) -> None:
    """A reload shows the same game, because the server keeps it."""
    server = start_server()
    page.goto(server.url)
    click_move(page, "e2", "e4")
    wait_for_player_turn(page)
    before = moves(page).text_content()
    assert before

    page.reload()
    wait_for_player_turn(page)
    expect(moves(page)).to_have_text(before)
    expect(square(page, "e4")).to_have_attribute("data-piece", "wP")


def test_new_game_as_black(page: Page, start_server: StartServer) -> None:
    """A new game as Black: the engine moves first, and the board turns."""
    server = start_server()
    page.goto(server.url)
    expect(page.get_by_test_id("status")).to_have_text("Your move.")

    page.get_by_test_id("new-game").click()
    dialog = page.get_by_test_id("new-game-dialog")
    expect(dialog).to_be_visible()
    dialog.get_by_label("Black").check()
    page.get_by_test_id("start-game").click()

    # The engine plays White, so it moves first. Black is at the bottom of the board.
    wait_for_player_turn(page)
    expect(page.locator("#bottom-name")).to_have_text("You (Black)")
    expect(page.locator("#board")).to_have_attribute("data-flipped", "true")
    assert len(api_state(page, server.url)["history"]) == 1


def test_new_game_from_fen(page: Page, start_server: StartServer) -> None:
    """A new game starts from the FEN that the player types."""
    server = start_server()
    page.goto(server.url)
    fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1"
    page.get_by_test_id("new-game").click()
    page.get_by_label("White").check()
    page.get_by_test_id("fen").fill(fen)
    page.get_by_test_id("start-game").click()

    expect(square(page, "e8")).to_have_attribute("data-piece", "bK")
    expect(square(page, "d1")).not_to_have_attribute("data-piece", re.compile(".*"))
    assert api_state(page, server.url)["start_fen"] == fen


def test_stop_makes_the_engine_move(page: Page, start_server: StartServer) -> None:
    """Move now stops a search that would not end, and the engine moves."""
    server = start_server(depth=ENDLESS_DEPTH)
    page.goto(server.url)
    click_move(page, "e2", "e4")
    expect(page.get_by_test_id("status")).to_have_text("The engine is thinking...")
    expect(page.get_by_test_id("stop")).to_be_enabled()

    page.get_by_test_id("stop").click()
    wait_for_player_turn(page)
    assert len(api_state(page, server.url)["history"]) == 2


def test_flip_is_kept_after_reload(page: Page, start_server: StartServer) -> None:
    """The page keeps the board orientation after a reload."""
    server = start_server()
    page.goto(server.url)
    expect(page.locator("#board")).to_have_attribute("data-flipped", "false")
    page.get_by_test_id("flip").click()
    expect(page.locator("#board")).to_have_attribute("data-flipped", "true")
    page.reload()
    expect(page.locator("#board")).to_have_attribute("data-flipped", "true")


def test_checkmate(page: Page, start_server: StartServer) -> None:
    """The page shows the checkmate and the king in check.

    After 1. f3 e5, White plays g4 and the engine mates with Qh4.
    """
    server = start_server(fen="rnbqkbnr/pppp1ppp/8/4p3/8/5P2/PPPPP1PP/RNBQKBNR w KQkq - 0 2")
    page.goto(server.url)
    click_move(page, "g2", "g4")
    expect(page.get_by_test_id("status")).to_have_text(
        "Checkmate. The engine wins.", timeout=ENGINE_TIMEOUT_MS
    )
    expect(square(page, "e1")).to_have_class(re.compile(r"\bcheck\b"))
    expect(moves(page)).to_contain_text("Qh4#")


def test_full_game_by_clicks(page: Page, start_server: StartServer) -> None:
    """Plays 12 moves of the player by clicks, with the first legal move each time."""
    server = start_server(depth=1)
    page.goto(server.url)
    for _ in range(12):
        wait_for_player_turn(page)
        state = api_state(page, server.url)
        move = state["legal_moves"][0]
        click_move(page, move["from"], move["to"])
        if move["promotion"]:
            page.get_by_test_id(f"promote-{move['promotion']}").click()
        expect(page.locator("#board")).not_to_have_attribute("data-version", str(state["version"]))
        if api_state(page, server.url)["status"] != "playing":
            break
    wait_for_player_turn(page)
    final = api_state(page, server.url)
    assert len(final["history"]) >= 24 or final["status"] != "playing"


def test_debug_panel(page: Page, start_server: StartServer) -> None:
    """The debug panel starts collapsed, shows the engine data, and stays open after a reload."""
    server = start_server()
    page.goto(server.url)
    panel = page.get_by_test_id("debug")
    expect(panel).not_to_have_attribute("open", re.compile(".*"))
    expect(page.get_by_test_id("debug-list")).to_be_hidden()

    panel.locator("summary").click()
    debug = page.get_by_test_id("debug-list")
    expect(debug).to_be_visible()
    expect(debug.locator('[data-debug="fen"]')).to_contain_text(api_state(page, server.url)["fen"])
    expect(debug).to_contain_text("depth 2, book off")
    expect(debug).to_contain_text("none in this game")

    click_move(page, "e2", "e4")
    wait_for_player_turn(page)
    state = api_state(page, server.url)
    report = state["debug"]["last_search"]
    expect(debug).to_contain_text(f"{report['san']} (ply 2)")
    expect(debug).to_contain_text(f"{report['nodes']:,}")
    expect(debug.locator('[data-debug="uci"]')).to_contain_text(
        f"position fen {state['start_fen']} moves e2e4 {state['history'][1]['uci']}"
    )

    page.reload()
    expect(page.get_by_test_id("debug-list")).to_be_visible()


def test_debug_panel_does_not_move(page: Page, start_server: StartServer) -> None:
    """A long game and an open panel do not move the debug panel on a wide screen."""
    server = start_server(depth=1)
    page.set_viewport_size({"width": 1280, "height": 800})
    page.goto(server.url)
    panel = page.get_by_test_id("debug")

    def panel_top() -> float:
        box = panel.bounding_box()
        assert box is not None
        return box["y"]

    start = panel_top()
    for _ in range(20):
        wait_for_player_turn(page)
        state = api_state(page, server.url)
        if state["status"] != "playing":
            break
        move = state["legal_moves"][-1]
        click_move(page, move["from"], move["to"])
        if move["promotion"]:
            page.get_by_test_id(f"promote-{move['promotion']}").click()
        expect(page.locator("#board")).not_to_have_attribute("data-version", str(state["version"]))
    wait_for_player_turn(page)
    assert panel_top() == start
    panel.locator("summary").click()
    expect(page.get_by_test_id("debug-list")).to_be_visible()
    assert panel_top() == start
