"""Fixtures for the browser tests: a `chess web` server for each test."""

from __future__ import annotations

import logging
import os
import subprocess
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import Protocol

import pytest

REPO = Path(__file__).resolve().parents[2]
STANDARD_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"

logger = logging.getLogger(__name__)


@dataclass(frozen=True)
class Server:
    """A running `chess web` server."""

    url: str
    process: subprocess.Popen[str]


class StartServer(Protocol):
    """Starts a server and returns it."""

    def __call__(self, *, fen: str = STANDARD_FEN, color: str = "white", depth: int = 2) -> Server:
        """Starts `chess web` with a start position, the player color, and the engine depth."""
        ...


def chess_binary() -> Path:
    """Returns the `chess` binary to test: `CHESS_BIN`, or the release build."""
    return Path(os.environ.get("CHESS_BIN", REPO / "target" / "release" / "chess"))


@pytest.fixture
def start_server() -> Iterator[StartServer]:
    """Starts `chess web` servers, and stops them after the test."""
    servers: list[Server] = []

    def start(*, fen: str = STANDARD_FEN, color: str = "white", depth: int = 2) -> Server:
        command = [
            str(chess_binary()),
            "web",
            "--no-open",
            "--no-book",
            "--port",
            "0",
            "--depth",
            str(depth),
            "--color",
            color,
            "--fen",
            fen,
        ]
        process = subprocess.Popen(command, stdout=subprocess.PIPE, text=True)
        assert process.stdout is not None
        first_line = process.stdout.readline()
        if not first_line.startswith("Play the engine at "):
            process.kill()
            pytest.fail(f"the server did not start: {first_line!r}")
        server = Server(url=first_line.removeprefix("Play the engine at ").strip(), process=process)
        logger.info("started %s", server.url)
        servers.append(server)
        return server

    yield start
    for server in servers:
        server.process.kill()
        server.process.wait()
