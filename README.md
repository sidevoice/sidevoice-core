<!-- Header: .github/assets/readme-header*.svg, from the Sidevoice brand's banner. Badges: shieldcn
     (https://shieldcn.dev), each a light/dark pair so the row follows the reader's GitHub theme. -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme-header-on-dark.svg" />
  <img alt="Sidevoice — Give your AI agent a voice. Keep the conversation." src=".github/assets/readme-header.svg" width="750" />
</picture>

<p>
  <a href="https://github.com/sidevoice/sidevoice-core/actions/workflows/release.yml"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/github/ci/sidevoice/sidevoice-core.svg?variant=secondary&size=sm&workflow=release.yml&branch=main&mode=dark" /><img alt="CI status" src="https://shieldcn.dev/github/ci/sidevoice/sidevoice-core.svg?variant=secondary&size=sm&workflow=release.yml&branch=main&mode=light" /></picture></a>
  <a href="LICENSE"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/github/license/sidevoice/sidevoice-core.svg?variant=secondary&size=sm&mode=dark" /><img alt="licence" src="https://shieldcn.dev/github/license/sidevoice/sidevoice-core.svg?variant=secondary&size=sm&mode=light" /></picture></a>
</p>

# sidevoice-core

The service that runs next to your AI agents in [Sidevoice](https://sidevoice.ai), the open source app for talking
with them. To use Sidevoice, [download the app](https://sidevoice.ai/#install).

Reading your AI agent's plans, diffs and summaries all day is tiring. **Sidevoice** turns the conversation you
already have with your agent into a voice call. The agent keeps its context and keeps writing as usual; it also
speaks its replies, and you answer by voice and can interrupt it — from the sofa, not only at your desk.

**sidevoice-core** is the part that runs on the machine where your agents run. It keeps that machine's
conversations, carries them between your devices and your agents as text and events, and decides which of your
devices may use it. The voice itself (listening, turns, transcription, speech) runs on your device, in
[sidevoice-voice](https://github.com/sidevoice/sidevoice-voice).

## How it fits

| Piece | Role |
|---|---|
| [sidevoice-connector](https://github.com/sidevoice/sidevoice-connector) | What you install on that machine. It gives your agents their voice tools and installs, starts and supervises this core. |
| **sidevoice-core** (this repository) | The conversations, next to the agents. |
| [sidevoice-desktop](https://github.com/sidevoice/sidevoice-desktop) | The app you call from. |
| [sidevoice-web](https://github.com/sidevoice/sidevoice-web) | The call interface the app bundles; it can also be served as a static site. |

Your **machine** is the computer where your agents run; a **device** is what you call from (the desktop
app, a browser). A device talks to the core directly once it is paired with it. You do not normally install the core yourself: the
connector installs the version it was released with.

## Status

What works today:

- Voice calls with your agent's conversation from paired devices: your device turns what you say into text, which
  reaches the conversation as a message, and speaks the agent's replies, which the core sends as text.
- What you did not hear is never played late: your device reports how far each reply was heard, and the agent is
  told what you missed.
- Several devices in the same conversation.
- One-time pairing codes, per-device tokens and immediate revocation.

To reach your machine from outside your network, serve it at a URL you control (a reverse proxy, say) and list that URL in `SIDEVOICE_PUBLIC_URLS`, so the pairing code carries it. The proxy must pass on the original `Host` ([Behind a reverse proxy](#behind-a-reverse-proxy)).

## Build it from source

Rust 1.98 and a C compiler:

```sh
cargo test --locked --all-features
cargo run --locked --release        # listens on 127.0.0.1:10829
```

`--help` lists its options. The connector starts it as `sidevoice-core --data-dir D --port P`; `D/core.json`
(mode 0600) then says where it listens and which credential the connector links with. Its local channel, `endpoint`
there, is a Unix socket on macOS and Linux and a named pipe on Windows, and serves only processes of the same user.
The socket is in the user's runtime directory (Linux `$XDG_RUNTIME_DIR`, macOS the per-user `$TMPDIR`), in a private
`sidevoice-<hash of D>` directory, so its path stays within the OS limit; without one (Linux with no login session)
it is `D/local.sock`.
`POST /api/local/shutdown` on it stops the core as `SIGTERM` does on Unix. On Windows another process asks the core to
leave by setting its named event `Local\sidevoice-stop-<pid>` (`sidevoice-platform`'s `stop`). `cargo xtask dist` builds,
packages and verifies this machine's release archive, exactly as a release does ([`RELEASING.md`](RELEASING.md)).

Compatibility with the latest published connector and web client is `cargo xtask compat`, run weekly in CI.

The conversation epoch, speech admission, playback fate and common push/pull notice contract is in
[`docs/conversation-flow.md`](docs/conversation-flow.md).

## Configuration

Its data — paired devices, the machine's identity key, the conversation journal — lives in
`SIDEVOICE_CORE_DATA_DIR`, else `core` inside the data directory all Sidevoice programs on the machine share (`SIDEVOICE_DATA_DIR`, else the OS's standard place: `~/Library/Application Support/Sidevoice` on macOS, `$XDG_DATA_HOME/sidevoice` on Linux, `%LOCALAPPDATA%\Sidevoice\Data` on Windows; `sidevoice-platform`'s `data_dir`). Every secret file there is created owner-only (mode 0600; on Windows a protected ACL for this user, SYSTEM and Administrators).

The shared models (`data_dir::models_dir`: `Models` in the program's folder of the OS standard place, e.g. `$XDG_DATA_HOME/sidevoice/Models` on Linux, `%LOCALAPPDATA%\Sidevoice\Models` on Windows, beside `Data`) are NOT in `SIDEVOICE_DATA_DIR`: one cache for every Sidevoice instance of the user. The core never writes it and the connector never removes it.

| Variable | What it does |
|---|---|
| `SIDEVOICE_PUBLIC_URLS` | Comma-separated additional addresses where devices can reach this machine directly; they go into pairing codes, and each one's host name is accepted in `Host`. Each must be `https://` (see Security). When bound to a network interface, the Core also includes its private IP addresses and actual port for native LAN pairing. |
| `SIDEVOICE_ALLOWED_HOSTS`, `SIDEVOICE_ALLOWED_ORIGINS` | The Host check, against DNS rebinding. Without an explicit Host list, numeric IP addresses are accepted in `Host` for direct network access; DNS names need an allowed Host, an allowed Origin or a `SIDEVOICE_PUBLIC_URLS` entry (each grants its own host name). When `SIDEVOICE_ALLOWED_HOSTS` is unset, three requests skip the Host check, so that a device can reach the machine through a new DNS name or reverse proxy without Core configuration: one with a valid device token (a bearer header, or the call socket's token subprotocol); the identity proof, which then signs the Host it was asked by (Security); and a CORS preflight from an explicitly configured Origin. Under a Host that passed only that way, every request but the call socket's upgrade must carry an explicitly configured Origin (the desktop app's, `VOICE_PUBLIC_ORIGIN`, `SIDEVOICE_ALLOWED_ORIGINS`): never one merely because it matches the Host, and none at all is refused too, so a native REST client there needs a configured Origin and a web page served under such a name needs its origin in `SIDEVOICE_ALLOWED_ORIGINS`. Setting `SIDEVOICE_ALLOWED_HOSTS` (even empty) turns all of that off, numeric-IP acceptance too, so every address not in it fails with 421: to name an address ahead of time, prefer `SIDEVOICE_ALLOWED_ORIGINS`. Pairing and discovery (`/api/rendezvous`) always keep the Host check. |
| `SIDEVOICE_CORE_HOST`, `SIDEVOICE_CORE_PORT` | Where to listen (default `127.0.0.1:10829`). |

The Connector binds the Core to all IPv4 interfaces by default. Its pairing code lists up to seven private IP
addresses on active interfaces (or the explicitly bound private IP), with the actual listening port, all `https`: the apps
connect to them directly and check the machine's own key (see Security, Transport). A configured
`SIDEVOICE_ALLOWED_HOSTS` still restricts the advertised addresses to those its Host policy accepts. The list is a
local hint, not a proof that another device can route to an address; firewall, network and browser policy still
apply. The Core's standalone bind default remains loopback.

### Behind a reverse proxy

A proxy on this computer reaches the Core over plain HTTP on loopback, as below. One on another computer, in another
container or a Kubernetes ingress does not come from loopback, so it must speak HTTPS to the Core
(`proxy_pass https://…:10829`), and so must a health probe from outside (`scheme: HTTPS` in Kubernetes). The Core's
certificate is signed by itself and carries no name: nginx does not check an upstream's certificate unless told to, Caddy
needs `tls_insecure_skip_verify`, and the network between the two is then yours to trust.

The proxy must pass on the original `Host` header. Caddy, Traefik and Nginx Proxy Manager do by default; nginx needs
`proxy_set_header Host $host;` (its default sends `127.0.0.1`), Apache `ProxyPreserveHost On`. The Core proves its
identity for the host name it was asked by and reads only `Host` (`X-Forwarded-Host` and `Forwarded` are ignored, as
a page can set them), so behind a proxy that rewrites `Host` the proof names `127.0.0.1` and the app refuses the
address as answering under another name. The port does not matter.

The proxy must also forward **only its own name**. A proxy that passes any `Host` on to the Core lets anyone on the
internet have the proof signed for a name of their choosing (a LAN address, a look-alike domain) and relay it, as if
they reached the Core's port directly. Caddy, Traefik and Nginx Proxy Manager route by name by default. In nginx, give
the Sidevoice block its `server_name` and make another block the `default_server`, answering 444:

```nginx
server {
    listen 443 ssl default_server;
    listen [::]:443 ssl default_server;
    ssl_reject_handshake on;   # or a certificate of its own
    return 444;
}

server {
    listen 443 ssl;
    listen [::]:443 ssl;
    server_name core.example.com;
    # ssl_certificate …
    location / {
        proxy_pass http://127.0.0.1:10829;
        proxy_set_header Host $host;
    }
}
```

## Security

- **Devices.** Every route except discovery, the identity proof and redeeming a pairing code needs a device token.
  A device gets one by redeeming a one-time code (valid ten minutes; a second try at a code that already paired a device is
  told so, `device.secret_used`); the core keeps only its hash, and revoking a
  device ends its open calls at once. Every paired device has the machine's full authority: there are no roles.
- **The log.** `GET /api/logs?source=&limit=&after=&wait=` gives any paired device the core's own log (`core.log` and the two
  older generations rotation keeps) in pages of whole lines: no `after` is the latest `limit` lines (1 to 1000, default
  200), `after` is the cursor of the last page and gives what was written since, and `wait` (seconds, held at most 25)
  holds the answer until a line is written. A cursor goes on through a rotation; once its generation is deleted the
  answer is `410`. `source=connector` gives the linked connector's log instead (`core` is the default): the core asks the
  connector for each page with `logs.read` over the v3 link, which the connector answers from its own `connector.log`
  generations, and no connector linked (or one that does not answer) is `503`. The cursor is the connector's. It
  needs the bearer on either listener (it is not a local path), and the connector cannot read the core's log over
  the link: `logs.read` goes core to connector only. A device may start 100
  reads in 10 seconds and have four waiting at once (`429` past either), and a read writes no log line.
- **Discovery** (`GET /api/rendezvous`, `GET /api/device/identity`) answers without a token and says only what
  pairing needs: that this is a Sidevoice machine, its fingerprint and public key, and a signature over the
  caller's nonce. The machine's name is given only to a paired device.
- **The identity proof is bound to its Host.** `GET /api/device/identity?nonce=` answers `signed_host` (the raw
  `Host` header's name: lowercase, no port, brackets or trailing dot) and `host_signature`, the machine key's
  signature over `sidevoice-node-identity-v2\n<signed_host>\n<nonce>`; a client checks it and that `signed_host` is
  the host name it connected to. Because of that binding it answers under any Host (unless
  `SIDEVOICE_ALLOWED_HOSTS` is set), but only to a configured Origin (below): a DNS-rebinding page in a browser gets no
  proof at all. A client accepts no
  answer without both fields. The older `signature`, over the bare nonce, is deprecated and sent only on the local
  channel (the desktop app's local host), never over TCP. No parseable `Host`, nothing signed. Under a Host let in
  only by this binding (or by a device token), every request must carry an explicitly configured Origin; the call
  socket's upgrade may carry none (a native client) or a configured one, never any other, which is what stops a
  rebinding page's WebSocket. A DNS-rebinding page's own requests never carry one: a same-origin GET sends no `Origin`, any
  other request sends the page's own, unconfigured, and browsers send no `Sec-Fetch-*` headers to a plain-http name,
  so those are not relied on. In every browser such a
  page therefore gets neither the proof nor the machine's fingerprint and public key, and reads nothing with a
  stolen token. Under a Host the policy accepts (loopback, a numeric IP without an allowlist, a configured name) the
  proof still answers without an Origin, as discovery always did: a page that reaches the Core under such a Host
  (through a proxy that rewrites `Host` to loopback for any name, say) can read the fingerprint, a stable identifier
  that tells it Sidevoice is installed, and with a stolen token every GET route. First contact needs the key, so the
  fingerprint is accepted; such a proxy already breaks both rules of "Behind a reverse proxy".
- **Network limits.** In each 60-second window the TCP listener allows 10 failed pairing attempts per peer IP and
  40 globally, or 60 failed authentication attempts per peer IP and 300 globally. Further attempts receive 429
  with `Retry-After`. It serves at most 256 concurrent HTTP or WebSocket connections. The peer is the direct TCP
  address (the proxy's address behind a proxy); forwarded headers are ignored. The local channel has no such limits.
- **Transport.** The port answers TLS 1.3, and plain HTTP only to a client on this computer (a loopback address); any
  other gets `403` `request.encryption_required`. The certificate is made from the machine's identity key at each start
  and says nothing about the machine: its key's SHA-256 is the `fp` of the pairing code, and that is all a client checks,
  together with the handshake's signature (the certificate itself is public). No session is ever resumed, since a resumed
  one shows no key, and there is no early data. **A client must never speak plain HTTP to another computer**: the
  refusal here keeps a client or a proxy from doing it by mistake, and protects nobody from an attacker in between, who can
  speak TLS to the core himself. Likewise "a client on this computer" is an address: a tunnel, `ssh -R` or a proxy running
  here comes from loopback too. A connection has ten seconds to say its first byte and finish its handshake.
- **The key is the machine.** Whoever has `node-identity.json` can answer as this machine, and a cloned disk answers as the
  original. A backup restored brings back the devices that were paired when it was made, removed ones included. There is
  no rotation: to replace the key, stop the core, delete that file and start it again. A core that starts with a new key
  removes every device paired by code, and their tokens stop working; this machine's own app stays. Pair them again.
- **Devices paired before the port was encrypted** are removed the same way, once, at the first start that encrypts.
- **Proxies are trusted.** A reverse proxy between a device and this machine terminates TLS on both sides: it sees the pairing
  secret redeemed through it, device tokens and all the traffic, including what you say as text and the agent's
  replies. The signed identity encrypts nothing, and it proves less than which machine answered: only that whatever
  answered could get this machine to sign for the name the device used. Anything that can reach the Core's port
  directly (on the LAN, over Tailscale, through a port forward) can send any `Host` and relay a proof; only TLS to the
  machine's own key (Transport, above) or to a name you trust stops that. Use only a proxy you trust, or reach the
  machine directly, which is encrypted end to end.
- **Crash reports.** The core sends **its own** crash reports to the developers (Sentry), on by default and never asked;
  one machine setting turns it off. When the core panics it keeps one record on the machine (`D/core/crashes`) and sends it
  at its next start, in the background, then deletes it. The record and the report hold a closed list and nothing else:
  the version, OS and architecture, the panic's location and backtrace (addresses, function names, bare file names, and the
  loaded modules that hold a frame, by bare name, for the debug files), the panic message only when it is a literal (else a
  marker and its length), the last 20 warning and error events of the core's own log with their time as an offset from
  the crash (`-12.345s`, no date) and their device, client and session ids as tokens of that record (`d1`, `c1`, `s1`),
  and a random per-machine id (128 bits, replaced after a year, never derived from the machine). No host name, user, IP,
  path, environment, log of a dependency or formatted message. At most 20 records, 1 MiB and 30 days; the same crash is one
  record with a count. Sending never delays or breaks the core: it runs on a thread of its own with timeouts, and a failure
  is one log line. A build with no DSN (every local and pull-request build) records but sends nothing.
  `sidevoice-core crash-reports on|off|status` is the setting (`D/core/crash-reports.json`, read again wherever it
  matters); **off** erases the machine id and every pending record, and nothing is recorded or sent while it holds. The
  desktop app on the same machine can set it too, over the local channel only (`PUT /api/local/crash-reports`
  `{"send": false}`, `GET` says it): the setting goes one way, app to core, and a change on the command line is not told to
  the app. No paired device (remote or not), no browser and no connector-link or MCP message can read or change it or list a
  record; the local channel serves only processes of the same user, as it does for shutdown.
- **Handled errors.** Under the same setting the core also reports **which** of its own errors it handled, not what they
  were about. An `error` event of the core's own log (never the panic's, never a dependency's) sends its stable error code
  (`error.type`), the place that logged it (a relative source file and line), the version, OS and architecture and the same
  random id; the event's message and fields are never read, so no text, value, path, host name or breadcrumb can go with it.
  Only the core's own error codes (the list in `rust/error.rs`) are sent: an event with any other value in that field, or
  none, is only counted in memory. At most one event per error code per day (UTC) and install; the day's list is
  `D/core/handled-errors.json`. They are sent after the core is serving, in the background,
  one at a time with the same timeouts as a crash report; after a failed send none is tried for ten minutes. **Off** sends
  nothing, queues nothing and erases that list with the machine id. A build with no DSN does not even watch for them.

Please report vulnerabilities privately through
[GitHub's security advisories](https://github.com/sidevoice/sidevoice-core/security/advisories/new), not in an issue.

## Layout

```
rust/              the core: one crate, the binary sidevoice-core
  runtime/         process configuration, launch handshake, listeners, shutdown
  server/          the device and connector surfaces (HTTP, WebSocket, Socket.IO) and the calls they carry
  control/         conversations, devices and pairing, latency, telemetry
  messages/        the message bundles: English only, one file per language
  storage/         private files and process locks
  platform/        the OS door: re-exports the shared crate below, plus the core-only concerns (signals)
platform/          sidevoice-platform: OS code shared with the connector (this user, the local channel)
tests/             integration tests
xtask/             build tooling: release archives, manifest, compatibility (`cargo xtask`)
```

## Contributing

Issues and pull requests are welcome. Read [`AGENTS.md`](AGENTS.md) first: it holds the rules for code, texts and
tests, for people and coding agents alike. Pull request titles follow
[Conventional Commits](https://www.conventionalcommits.org) (CI checks them) and become the squashed commit, from
which release notes are written ([`RELEASING.md`](RELEASING.md)).

## Licence

[Apache-2.0](LICENSE). The Sidevoice name and logo are trademarks: forks are welcome under their own name — see
[`TRADEMARKS.md`](TRADEMARKS.md).
