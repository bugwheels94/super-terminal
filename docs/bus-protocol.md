# Bus protocol (v1)

The contract between a **hub** (Super Terminal) and its **clients** (the Hammerspoon
Spoon, the Super Terminal UI). A client that only uses what's below works with any hub
that implements it, and the reverse: either side can be replaced.

## Transport

WebSocket at `<hub>/ws` (Super Terminal: `ws://127.0.0.1:3879/ws`). JSON text frames.

| Direction | Frame |
|---|---|
| request | `{"namespace": "bus", "name": "<op>", "id": 1, "data": {...}}` |
| reply | `{"id": 1, "data": ...}` or `{"id": 1, "error": "..."}` |
| change | `{"name": "bus-change", "data": <change>}` (after `get:items`) |

Ops:
- `get:items` `{topic?}`: reply `{items: [<item>], seq, host}`, then changes follow.
  `topic` is a pattern: `*` matches one level, `#` the rest (`agent/#`).
- `post:publish` `{topic, key?, data, retain?, clear?, ttl?}`: with `key` (or
  `retain: true`) it sets an item, with `clear: true` it removes one, otherwise it's an event.

Shapes:
- item: `{id, topic, key, data, origin, updatedAt, stale}`. `origin` is
  `{host, connection?, connectionName?, project?, terminal?, terminalTitle?}`;
  `connection` is set on items mirrored from another machine, and `stale` while that
  machine is unreachable.
- change: `{op: "set", item, new, seq}`, `{op: "clear", item, seq}` or `{op: "event", event, seq}`.
- event: `{topic, data, origin, at}`.

## Topics

| Topic | From | Kind | Data |
|---|---|---|---|
| `agent/<agent>` | hub | item, key = session | `{state: "needs_input", kind, title, detail, cwd, session, agent}` |
| `project` | hub | item, key = project id | `{name, running}` |
| `ui/focus` | client | event | `{terminal, connection?}`: focus that terminal in the window showing it |

- `kind` is `permission`, `question`, `plan`, `done`, `idle`, `error` or `notice`.
  Clients treat any item whose `data.state` is `needs_input` as "needs you",
  whatever its topic.
- An item's `origin.project` is the key of the `project` item it belongs to.
- `project` items are the hub's own when `origin.connection` is unset.

## Windows

A hub's project windows are titled so clients can tell which project a window shows.
Super Terminal: `<name> | Super Terminal`, where `<name>` is the `project` item's
`data.name` (the Spoon's `windowTitle` option is the matching Lua pattern).
