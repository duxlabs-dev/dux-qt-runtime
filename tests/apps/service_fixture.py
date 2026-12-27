"""Supply invented clipboard and catalog replies on the sweep's private DMS socket."""

import asyncio
import json
import sys

LIMIT = 16 << 20


def response(method, params):
    if method in ("plugins.list", "plugins.listInstalled"):
        return []
    if method == "clipboard.search":
        rows = []
        for i, text in enumerate(
            ("one note", "two lines\nfrom Aster", "#519aad", "https://example.invalid/")
        ):
            pinned = i == 3
            if (
                pinned == params.get("pinned", False)
                and params.get("query", "").lower() in text.lower()
            ):
                rows.append(
                    dict(
                        id=i + 1,
                        preview=text,
                        mimeType="text/plain",
                        size=len(text),
                        pinned=pinned,
                        isImage=False,
                        timestamp="2026-12-16T10:15:00Z",
                    )
                )
        print("HISTORY", len(rows), flush=True)
        return dict(entries=rows, total=len(rows), hasMore=False)
    if method.startswith("clipboard."):
        return dict(supported=False, enabled=True, historyCount=4)


def encode(data):
    return (json.dumps(data, separators=(",", ":")) + "\n").encode()


async def client(reader, writer):
    remote, upstream = await asyncio.open_unix_connection(sys.argv[1], limit=LIMIT)

    async def forward(source, dest, requests):
        while line := await source.readline():
            if requests:
                msg = json.loads(line)
                result = response(msg.get("method", ""), msg.get("params") or {})
                if result is not None:
                    writer.write(encode(dict(id=msg["id"], result=result)))
                    await writer.drain()
                    continue
            elif b'"capabilities"' in line:
                msg = json.loads(line)
                result = msg.get("result")
                if isinstance(result, dict) and result.get("service") == "server":
                    caps = result["data"]["capabilities"]
                    if "clipboard" not in caps:
                        caps.append("clipboard")
                        line = encode(msg)
            dest.write(line)
            await dest.drain()

    tasks = [
        asyncio.create_task(forward(reader, upstream, True)),
        asyncio.create_task(forward(remote, writer, False)),
    ]
    try:
        await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
    finally:
        for task in tasks:
            task.cancel()
        writer.close()
        upstream.close()
        for result in await asyncio.gather(*tasks, return_exceptions=True):
            if isinstance(result, Exception) and not isinstance(
                result, ConnectionError
            ):
                raise result


async def main():
    async with await asyncio.start_unix_server(
        client, sys.argv[2], limit=LIMIT
    ) as server:
        await server.serve_forever()


if __name__ == "__main__":
    asyncio.run(main())
