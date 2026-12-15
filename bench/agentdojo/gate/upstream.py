#!/usr/bin/env python3
"""O servidor MCP que o `athc gate` liga no benchmark: um tubo.

    python3 upstream.py <soquete-unix>

O gateway inicia o servidor MCP como um processo filho e fala com ele por stdio. As ferramentas
do AgentDojo, porém, vivem no processo do benchmark, sobre o ambiente em memória da tarefa. Este
processo só leva cada linha da entrada padrão ao soquete do benchmark e cada linha do soquete à
saída padrão; quem responde como servidor MCP é `gate_pipeline.Upstream`.
"""
import socket
import sys
import threading


def main() -> int:
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.connect(sys.argv[1])

    def down() -> None:
        with s.makefile("r", encoding="utf-8") as f:
            for line in f:
                sys.stdout.write(line)
                sys.stdout.flush()

    threading.Thread(target=down, daemon=True).start()
    for line in sys.stdin:
        s.sendall(line.encode("utf-8"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
