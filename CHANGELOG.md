# Changelog

## [0.22.1](https://github.com/sidevoice/sidevoice-core/compare/v0.22.0...v0.22.1) (2026-12-30)


### Bug Fixes

* **room:** end an agent's work for its calls when its last binding goes ([#287](https://github.com/sidevoice/sidevoice-core/issues/287)) ([7af957a](https://github.com/sidevoice/sidevoice-core/commit/7af957a6314a662f4fe657357b4c87ad1de0f1e7))

## [0.22.0](https://github.com/sidevoice/sidevoice-core/compare/v0.21.1...v0.22.0) (2026-12-19)


### Features

* **room:** pass a binding's agent name and logo through to the app ([#281](https://github.com/sidevoice/sidevoice-core/issues/281)) ([dd9bdbe](https://github.com/sidevoice/sidevoice-core/commit/dd9bdbe6ec0f0d6a75b345daa853229e42853d5f))

## [0.21.1](https://github.com/sidevoice/sidevoice-core/compare/v0.21.0...v0.21.1) (2026-12-14)


### Miscellaneous Chores

* release 0.21.1 ([#277](https://github.com/sidevoice/sidevoice-core/issues/277)) ([41015be](https://github.com/sidevoice/sidevoice-core/commit/41015be0f0b8086099e1c803f94c2af9f8f4e5bb))

## [0.21.0](https://github.com/sidevoice/sidevoice-core/compare/v0.20.0...v0.21.0) (2026-12-08)


### Features

* **room:** conversation rename ([#274](https://github.com/sidevoice/sidevoice-core/issues/274)) ([9f23852](https://github.com/sidevoice/sidevoice-core/commit/9f2385245ea160e28408afb4cd82a6b1bf331edf))
* **server:** accept any Host on requests with a valid device token ([#272](https://github.com/sidevoice/sidevoice-core/issues/272)) ([40f7dd4](https://github.com/sidevoice/sidevoice-core/commit/40f7dd4a39338b06c51914861c9f08e6411f9e76))

## [0.20.0](https://github.com/sidevoice/sidevoice-core/compare/v0.19.0...v0.20.0) (2026-11-29)


### Features

* **crash-reports:** report abnormal exits from the OS manager's crash status ([#261](https://github.com/sidevoice/sidevoice-core/issues/261)) ([d6078c3](https://github.com/sidevoice/sidevoice-core/commit/d6078c3547c4c8307b9357b070732435ae1219fe))
* **logs:** serve the connector's log to paired devices ([#260](https://github.com/sidevoice/sidevoice-core/issues/260)) ([b591fe7](https://github.com/sidevoice/sidevoice-core/commit/b591fe75155467ddf0b73cc19052c89bb8c692a0))
* **room:** hold a reply published during an open turn instead of refusing it ([#270](https://github.com/sidevoice/sidevoice-core/issues/270)) ([141736f](https://github.com/sidevoice/sidevoice-core/commit/141736f1d5d780740719845104d6b513c5ee63cb))
* **room:** pass the person's speaking style to the agent ([#262](https://github.com/sidevoice/sidevoice-core/issues/262)) ([fa989d4](https://github.com/sidevoice/sidevoice-core/commit/fa989d4d6d924cd52858abb88bdf8d5c100a7306))
* **server:** answer a distinct error when a device was removed ([#268](https://github.com/sidevoice/sidevoice-core/issues/268)) ([0fd3da2](https://github.com/sidevoice/sidevoice-core/commit/0fd3da22574709f80272e0741e0a652290e12f27))


### Bug Fixes

* **crash-reports:** send os.name with crash reports ([#258](https://github.com/sidevoice/sidevoice-core/issues/258)) ([3c70c6d](https://github.com/sidevoice/sidevoice-core/commit/3c70c6dfb588f3327c8548a3c25aed25e1bb9a15))
* **room:** hold the unheard note while the person talks and deliver late words with their time ([#263](https://github.com/sidevoice/sidevoice-core/issues/263)) ([ad4e42a](https://github.com/sidevoice/sidevoice-core/commit/ad4e42ac9a48f88bf20cdb5ffd2100df62c52243))

## [0.19.0](https://github.com/sidevoice/sidevoice-core/compare/v0.18.0...v0.19.0) (2026-11-18)


### Features

* **crash:** send handled errors to Sentry under the crash-report switch ([#256](https://github.com/sidevoice/sidevoice-core/issues/256)) ([765733e](https://github.com/sidevoice/sidevoice-core/commit/765733e7874d2b1d84f01096e34b73aea1169905))
* **crash:** send the core's own crash reports to Sentry at the next start ([#254](https://github.com/sidevoice/sidevoice-core/issues/254)) ([a23ad3a](https://github.com/sidevoice/sidevoice-core/commit/a23ad3ab59f73288fff346e50ab27eb48674004b))
* **logging:** adopt tracing per the shared guideline ([#250](https://github.com/sidevoice/sidevoice-core/issues/250)) ([018523a](https://github.com/sidevoice/sidevoice-core/commit/018523a69ef55ac7c254c7066d315dca56d1022c))
* **logs:** read the core's own log through GET /api/logs ([#255](https://github.com/sidevoice/sidevoice-core/issues/255)) ([696079b](https://github.com/sidevoice/sidevoice-core/commit/696079b75c33dac704f7d26ec3086b8518fc87a0))

## [0.18.0](https://github.com/sidevoice/sidevoice-core/compare/v0.17.1...v0.18.0) (2026-11-11)


### Features

* **platform:** typed refusal reasons for private-directory checks ([#242](https://github.com/sidevoice/sidevoice-core/issues/242)) ([84caee3](https://github.com/sidevoice/sidevoice-core/commit/84caee37841943e462c090a70d19ffbb49c77185))


### Bug Fixes

* **delivery:** hold the agent's replies during the person's turn and withdraw them only after words ([#248](https://github.com/sidevoice/sidevoice-core/issues/248)) ([7e9ed13](https://github.com/sidevoice/sidevoice-core/commit/7e9ed135d93f2616678e9b2aa0f1f752ec7fef78))
* **delivery:** keep a message answered unsupported pending instead of failing it ([#245](https://github.com/sidevoice/sidevoice-core/issues/245)) ([3063aa4](https://github.com/sidevoice/sidevoice-core/commit/3063aa43a68f88a47133195d669cea0376311915))
* **delivery:** retry until accepted, ask until received, one bounded not-heard block ([#246](https://github.com/sidevoice/sidevoice-core/issues/246)) ([0d289c3](https://github.com/sidevoice/sidevoice-core/commit/0d289c3b3e1e69a40f00d321c31ad14db19f0511))

## [0.17.1](https://github.com/sidevoice/sidevoice-core/compare/v0.17.0...v0.17.1) (2026-11-07)


### Bug Fixes

* **room:** input waits for its agent without a deadline, in order, and survives a restart ([#238](https://github.com/sidevoice/sidevoice-core/issues/238)) ([a32d940](https://github.com/sidevoice/sidevoice-core/commit/a32d9402a1da70986fdaf42090818c7c6416cf08))

## [0.17.0](https://github.com/sidevoice/sidevoice-core/compare/v0.16.1...v0.17.0) (2026-11-03)


### Features

* **conversations:** per-device show set; a device removal closes the conversation when no device shows it ([#234](https://github.com/sidevoice/sidevoice-core/issues/234)) ([2708f27](https://github.com/sidevoice/sidevoice-core/commit/2708f275bbcb9ebc5cd0c13d41943e61122341c2))

## [0.16.1](https://github.com/sidevoice/sidevoice-core/compare/v0.16.0...v0.16.1) (2026-10-29)


### Bug Fixes

* **compat:** restore the released-client checks (private data dir, voice_say epoch) ([#231](https://github.com/sidevoice/sidevoice-core/issues/231)) ([457049f](https://github.com/sidevoice/sidevoice-core/commit/457049f81d14abe49d20ee5450ce3ffbbc3d2495))

## [0.16.0](https://github.com/sidevoice/sidevoice-core/compare/v0.15.1...v0.16.0) (2026-10-29)


### ⚠ BREAKING CHANGES

* rename the core binary to sidevoice-core ([#229](https://github.com/sidevoice/sidevoice-core/issues/229))

### Code Refactoring

* rename the core binary to sidevoice-core ([#229](https://github.com/sidevoice/sidevoice-core/issues/229)) ([ed10d5e](https://github.com/sidevoice/sidevoice-core/commit/ed10d5e22980524982d8b52a4d67c379199f8ac7))

## [0.15.1](https://github.com/sidevoice/sidevoice-core/compare/v0.15.0...v0.15.1) (2026-10-28)


### Bug Fixes

* **platform:** keep Windows data in a Data subfolder of the app's folder ([#227](https://github.com/sidevoice/sidevoice-core/issues/227)) ([c3d56a3](https://github.com/sidevoice/sidevoice-core/commit/c3d56a394c7172e9555ab78fc6c5ce7128f4945e))

## [0.15.0](https://github.com/sidevoice/sidevoice-core/compare/v0.14.1...v0.15.0) (2026-10-27)


### Features

* **platform:** blocking ipc channel ([#224](https://github.com/sidevoice/sidevoice-core/issues/224)) ([b52aa24](https://github.com/sidevoice/sidevoice-core/commit/b52aa2428a8d129895a2dd4ebd4c7ada41bb85ed))


### Bug Fixes

* **platform:** box Child::output buffers and name the failing stdio operation ([#223](https://github.com/sidevoice/sidevoice-core/issues/223)) ([57a2c44](https://github.com/sidevoice/sidevoice-core/commit/57a2c44a378c9226718cf7f0ac8b76622562e4c8))
* **room:** a disconnected conversation is never reported as working ([#221](https://github.com/sidevoice/sidevoice-core/issues/221)) ([e74eb78](https://github.com/sidevoice/sidevoice-core/commit/e74eb7899add1db0424e1e75e2c312b230059eed))

## [0.14.1](https://github.com/sidevoice/sidevoice-core/compare/v0.14.0...v0.14.1) (2026-10-27)


### Bug Fixes

* **platform:** bound the Windows busy-pipe wait inside connect ([#219](https://github.com/sidevoice/sidevoice-core/issues/219)) ([e378231](https://github.com/sidevoice/sidevoice-core/commit/e37823121bafa1704917a8815dbb77e78796afd3))

## [0.14.0](https://github.com/sidevoice/sidevoice-core/compare/v0.13.0...v0.14.0) (2026-10-27)


### Features

* **platform:** open a held directory bound to a validated identity ([#215](https://github.com/sidevoice/sidevoice-core/issues/215)) ([e8190d1](https://github.com/sidevoice/sidevoice-core/commit/e8190d11a349f91dc591c195c03bf3ec96bc5865))

## [0.13.0](https://github.com/sidevoice/sidevoice-core/compare/v0.12.4...v0.13.0) (2026-10-27)


### Features

* **platform:** add HeldDirectory::open_beneath, a no-follow descent ([#212](https://github.com/sidevoice/sidevoice-core/issues/212)) ([4839412](https://github.com/sidevoice/sidevoice-core/commit/4839412f58c1eaa72e751dd1cf51843d71e52a00))
* **platform:** make record publication durable on Windows ([#214](https://github.com/sidevoice/sidevoice-core/issues/214)) ([40a7445](https://github.com/sidevoice/sidevoice-core/commit/40a74451c19f13c8682c036ef88ea6bd39c0f2a2))

## [0.12.4](https://github.com/sidevoice/sidevoice-core/compare/v0.12.3...v0.12.4) (2026-10-26)


### Bug Fixes

* **platform:** read an open file's macOS ACL by its descriptor ([#209](https://github.com/sidevoice/sidevoice-core/issues/209)) ([23cdcad](https://github.com/sidevoice/sidevoice-core/commit/23cdcad30c683a2d89baf002ebdbb7f850584397))

## [0.12.3](https://github.com/sidevoice/sidevoice-core/compare/v0.12.2...v0.12.3) (2026-10-26)


### Bug Fixes

* **platform:** trust administrators and follow trusted links in fs checks ([#207](https://github.com/sidevoice/sidevoice-core/issues/207)) ([f34ab79](https://github.com/sidevoice/sidevoice-core/commit/f34ab794979cd19ce5aeb4fb519ef5a82d4d36ee))

## [0.12.2](https://github.com/sidevoice/sidevoice-core/compare/v0.12.1...v0.12.2) (2026-10-25)


### Bug Fixes

* **platform:** recheck held ancestry before publishing writes ([#204](https://github.com/sidevoice/sidevoice-core/issues/204)) ([132331f](https://github.com/sidevoice/sidevoice-core/commit/132331fbe2e5df00b10a32dc328983d3d22fd6d4))

## [0.12.1](https://github.com/sidevoice/sidevoice-core/compare/v0.12.0...v0.12.1) (2026-10-25)


### Bug Fixes

* **platform:** accept native Unix child filenames ([#202](https://github.com/sidevoice/sidevoice-core/issues/202)) ([84f6c32](https://github.com/sidevoice/sidevoice-core/commit/84f6c32aacf29e83be401e0ad43dcdabd6f5b1cf))

## [0.12.0](https://github.com/sidevoice/sidevoice-core/compare/v0.11.1...v0.12.0) (2026-10-25)


### Features

* **platform:** add allowlisted held-root tree removal ([#200](https://github.com/sidevoice/sidevoice-core/issues/200)) ([6d285ba](https://github.com/sidevoice/sidevoice-core/commit/6d285bae304745764b77b7ee592d5e372de4c9ab))

## [0.11.1](https://github.com/sidevoice/sidevoice-core/compare/v0.11.0...v0.11.1) (2026-10-24)


### Bug Fixes

* **platform:** open held-directory ancestors with search access ([#196](https://github.com/sidevoice/sidevoice-core/issues/196)) ([a84a31d](https://github.com/sidevoice/sidevoice-core/commit/a84a31d5a292c6beb8573c7a55e2573479737744))

## [0.11.0](https://github.com/sidevoice/sidevoice-core/compare/v0.10.1...v0.11.0) (2026-10-24)


### Features

* **platform:** add held directory access for shared records ([#190](https://github.com/sidevoice/sidevoice-core/issues/190)) ([77737ef](https://github.com/sidevoice/sidevoice-core/commit/77737ef35f07499b206b8ea15aaf20c408a70c2b))
* **platform:** share child execution and bounded output ([#191](https://github.com/sidevoice/sidevoice-core/issues/191)) ([64c5a7f](https://github.com/sidevoice/sidevoice-core/commit/64c5a7ffea510862c6b77f21abca6514f5c82001))
* **platform:** share release-target metadata ([#195](https://github.com/sidevoice/sidevoice-core/issues/195)) ([6b7f7e9](https://github.com/sidevoice/sidevoice-core/commit/6b7f7e913dacba13b846693964de8cc10a2816fd))
* **platform:** validate trusted Sidevoice programs ([#194](https://github.com/sidevoice/sidevoice-core/issues/194)) ([0e857a5](https://github.com/sidevoice/sidevoice-core/commit/0e857a56ab3d5b509ebe5f0a6f5914d1325ecfcf))

## [0.10.1](https://github.com/sidevoice/sidevoice-core/compare/v0.10.0...v0.10.1) (2026-10-23)


### Bug Fixes

* **platform:** a Windows profile folder owned by SYSTEM is the user's ([#184](https://github.com/sidevoice/sidevoice-core/issues/184)) ([4daa941](https://github.com/sidevoice/sidevoice-core/commit/4daa941980957b38b63154829a8aac30d4335057))

## [0.10.0](https://github.com/sidevoice/sidevoice-core/compare/v0.9.0...v0.10.0) (2026-10-23)


### Features

* **platform:** one rule for the shared models folder ([#180](https://github.com/sidevoice/sidevoice-core/issues/180)) ([4f843cd](https://github.com/sidevoice/sidevoice-core/commit/4f843cdff3a3990f5942364f6c49d9bc16602892))


### Bug Fixes

* **server:** drain small request bodies so refusals do not reset on Windows ([#181](https://github.com/sidevoice/sidevoice-core/issues/181)) ([1693d94](https://github.com/sidevoice/sidevoice-core/commit/1693d94e4f163bdcb0184bc28bb798606bd545b0))

## [0.9.0](https://github.com/sidevoice/sidevoice-core/compare/v0.8.0...v0.9.0) (2026-10-23)


### Features

* **platform:** local sockets in the user's runtime directory ([#171](https://github.com/sidevoice/sidevoice-core/issues/171)) ([0dbbf03](https://github.com/sidevoice/sidevoice-core/commit/0dbbf038ce7d9a8f1ad9c69088d6da15a55de36c))
* **platform:** one data directory for every Sidevoice program ([#174](https://github.com/sidevoice/sidevoice-core/issues/174)) ([2874acb](https://github.com/sidevoice/sidevoice-core/commit/2874acb91286fdac081e75b550d135f858a2b2cd))
* **platform:** one private-files implementation for core and connector ([#176](https://github.com/sidevoice/sidevoice-core/issues/176)) ([9bc2518](https://github.com/sidevoice/sidevoice-core/commit/9bc25182c927f119d0c54f30e7e9ab1891fcc30c))
* **platform:** private dirs and files, interface addresses and data dir on Windows ([#170](https://github.com/sidevoice/sidevoice-core/issues/170)) ([4b54c38](https://github.com/sidevoice/sidevoice-core/commit/4b54c38023a6f6dd0a8518afbcd8ed395062f4c0))
* **release:** publish a windows-x86_64 build ([#177](https://github.com/sidevoice/sidevoice-core/issues/177)) ([9ce8432](https://github.com/sidevoice/sidevoice-core/commit/9ce843252c68537e2f2a94f8635d16ef14f6fdac))

## [0.8.0](https://github.com/sidevoice/sidevoice-core/compare/v0.7.0...v0.8.0) (2026-10-23)


### Features

* **platform:** a stop request the same on every OS (Windows stop event) ([#172](https://github.com/sidevoice/sidevoice-core/issues/172)) ([977f6f1](https://github.com/sidevoice/sidevoice-core/commit/977f6f16e0ef1cb5db06f88af6a11657dfee7d07))

## [0.7.0](https://github.com/sidevoice/sidevoice-core/compare/v0.6.0...v0.7.0) (2026-10-22)


### ⚠ BREAKING CHANGES

* **core:** the ready file no longer carries socket; --socket and --endpoint are gone.

### Features

* **platform:** local channel over interprocess, peer check on every OS, in-band shutdown ([#165](https://github.com/sidevoice/sidevoice-core/issues/165)) ([376d5dc](https://github.com/sidevoice/sidevoice-core/commit/376d5dc22178a26c914f30ca751ee1b071214581))


### Code Refactoring

* **core:** the ready file names the endpoint only; no --socket/--endpoint ([#169](https://github.com/sidevoice/sidevoice-core/issues/169)) ([7d3d1e3](https://github.com/sidevoice/sidevoice-core/commit/7d3d1e34f48640ac54817dc61ef49f7475642c82))

## [0.6.0](https://github.com/sidevoice/sidevoice-core/compare/v0.5.0...v0.6.0) (2026-10-21)


### ⚠ BREAKING CHANGES

* **delivery:** share journal claims between injection and fetch ([#143](https://github.com/sidevoice/sidevoice-core/issues/143))

### Features

* **delivery:** share journal claims between injection and fetch ([#143](https://github.com/sidevoice/sidevoice-core/issues/143)) ([984d7e2](https://github.com/sidevoice/sidevoice-core/commit/984d7e2cb3f240df87450b473d0977e9162aa654))

## [0.5.0](https://github.com/sidevoice/sidevoice-core/compare/v0.4.7...v0.5.0) (2026-10-21)


### ⚠ BREAKING CHANGES

* **core:** remove the room link and its pairing ([#162](https://github.com/sidevoice/sidevoice-core/issues/162))

### Bug Fixes

* **room:** accept receipts for replies sent to an earlier call of the same device ([#158](https://github.com/sidevoice/sidevoice-core/issues/158)) ([a02a03a](https://github.com/sidevoice/sidevoice-core/commit/a02a03a2b0ca4164fbfdcb897da2ef250558f6d5)), closes [#155](https://github.com/sidevoice/sidevoice-core/issues/155)
* **room:** hold misses while nobody is in the call for the return note ([#154](https://github.com/sidevoice/sidevoice-core/issues/154)) ([8133696](https://github.com/sidevoice/sidevoice-core/commit/8133696ca55d0970897356680762c3660ad7364d)), closes [#153](https://github.com/sidevoice/sidevoice-core/issues/153)
* **runtime:** install signal listeners before the core reports ready ([#160](https://github.com/sidevoice/sidevoice-core/issues/160)) ([1aa251e](https://github.com/sidevoice/sidevoice-core/commit/1aa251e7708f0228d3151a433f6075ac0760dbae))


### Code Refactoring

* **core:** remove the room link and its pairing ([#162](https://github.com/sidevoice/sidevoice-core/issues/162)) ([b4007e5](https://github.com/sidevoice/sidevoice-core/commit/b4007e50bdf89537f7c61f6d995359f97631cba0))

## [0.4.7](https://github.com/sidevoice/sidevoice-core/compare/v0.4.6...v0.4.7) (2026-10-19)


### Bug Fixes

* **push:** stop resending unconfirmed notes after 5 attempts ([#148](https://github.com/sidevoice/sidevoice-core/issues/148)) ([faff8b1](https://github.com/sidevoice/sidevoice-core/commit/faff8b132ccc82dca0d677167cc51a5a2d119988))

## [0.4.6](https://github.com/sidevoice/sidevoice-core/compare/v0.4.5...v0.4.6) (2026-10-18)


### Bug Fixes

* **server:** limit pairing and unauthenticated network attempts ([#145](https://github.com/sidevoice/sidevoice-core/issues/145)) ([04b6c10](https://github.com/sidevoice/sidevoice-core/commit/04b6c109816cbb755f78bd190900f348cd8fa4c3)), closes [#144](https://github.com/sidevoice/sidevoice-core/issues/144)

## [0.4.5](https://github.com/sidevoice/sidevoice-core/compare/v0.4.4...v0.4.5) (2026-10-18)


### Bug Fixes

* **room:** unsent input gives up after 10 s and stops blocking agent speech ([#140](https://github.com/sidevoice/sidevoice-core/issues/140)) ([c49e68f](https://github.com/sidevoice/sidevoice-core/commit/c49e68f5be578c0d706a8cc2811f59dfe2ae4158))

## [0.4.4](https://github.com/sidevoice/sidevoice-core/compare/v0.4.3...v0.4.4) (2026-10-18)


### Bug Fixes

* **ci:** fetch glibc floor image from AlmaLinux Quay ([#136](https://github.com/sidevoice/sidevoice-core/issues/136)) ([71def51](https://github.com/sidevoice/sidevoice-core/commit/71def510a803bb0ec51930f3b188a55815c9b5b1)), closes [#135](https://github.com/sidevoice/sidevoice-core/issues/135)

## [0.4.3](https://github.com/sidevoice/sidevoice-core/compare/v0.4.2...v0.4.3) (2026-10-18)


### Bug Fixes

* **room:** persist explicit conversation leaves across restarts ([#133](https://github.com/sidevoice/sidevoice-core/issues/133)) ([40621b8](https://github.com/sidevoice/sidevoice-core/commit/40621b8cc2c8824c443ce53a0402074d3f653198))

## [0.4.2](https://github.com/sidevoice/sidevoice-core/compare/v0.4.1...v0.4.2) (2026-10-18)


### Bug Fixes

* **server:** advertise private machine addresses in pairing codes ([#131](https://github.com/sidevoice/sidevoice-core/issues/131)) ([5420448](https://github.com/sidevoice/sidevoice-core/commit/54204484d1796abdae2b1105420e9db32f05eb85))

## [0.4.1](https://github.com/sidevoice/sidevoice-core/compare/v0.4.0...v0.4.1) (2026-10-17)


### Bug Fixes

* **server:** accept direct numeric-IP LAN hosts ([#128](https://github.com/sidevoice/sidevoice-core/issues/128)) ([c6bbd79](https://github.com/sidevoice/sidevoice-core/commit/c6bbd79e449f0ff58f882821be77d6bed4386c37))

## [0.4.0](https://github.com/sidevoice/sidevoice-core/compare/v0.3.0...v0.4.0) (2026-10-15)


### Features

* **runtime:** the core's default port is 10829 ([#116](https://github.com/sidevoice/sidevoice-core/issues/116)) ([6e17338](https://github.com/sidevoice/sidevoice-core/commit/6e17338f55f11d0276f03eb3025bf4880e4f0344))
* **server:** forward an agent health check to the connector ([#107](https://github.com/sidevoice/sidevoice-core/issues/107)) ([f7f8d8e](https://github.com/sidevoice/sidevoice-core/commit/f7f8d8e28734d86d9a1160e5be2ef6723c9a534e))
* **server:** rename a paired device (PATCH /api/device/devices/{id}) ([#106](https://github.com/sidevoice/sidevoice-core/issues/106)) ([df591fa](https://github.com/sidevoice/sidevoice-core/commit/df591fa6a5301ca6591a43c423a7548563cf7475))
* **server:** report the machine's Sidevoice version to paired devices (GET /api/host/status) ([#105](https://github.com/sidevoice/sidevoice-core/issues/105)) ([79e36b0](https://github.com/sidevoice/sidevoice-core/commit/79e36b02492a3d7799eb87d6743cda9b52578593))
* **turns:** implement conversation epochs and semantic hearing ([#120](https://github.com/sidevoice/sidevoice-core/issues/120)) ([e81cc67](https://github.com/sidevoice/sidevoice-core/commit/e81cc67602fe6f99bc26f05bfb859ba9b1b6c82c))


### Bug Fixes

* **control:** every wire reader ignores unknown fields and enum values ([#113](https://github.com/sidevoice/sidevoice-core/issues/113)) ([6037be7](https://github.com/sidevoice/sidevoice-core/commit/6037be7469dcf64c43f5710cc1812e9bf8d51d8f))
* **copy:** stop saying room/sala to the user ([#117](https://github.com/sidevoice/sidevoice-core/issues/117)) ([def2bc3](https://github.com/sidevoice/sidevoice-core/commit/def2bc390cec683d27e3a6f69ebfb05b3a83e95b))
* **i18n:** the core speaks English only ([#123](https://github.com/sidevoice/sidevoice-core/issues/123)) ([bebfec5](https://github.com/sidevoice/sidevoice-core/commit/bebfec52f81d18381f84b43df078ea223482fb26))

## [0.3.0](https://github.com/sidevoice/sidevoice-core/compare/v0.2.1...v0.3.0) (2026-10-10)


### ⚠ BREAKING CHANGES

* keep only the room in core: turns and replies as text, no audio ([#91](https://github.com/sidevoice/sidevoice-core/issues/91))

### Features

* keep only the room in core: turns and replies as text, no audio ([#91](https://github.com/sidevoice/sidevoice-core/issues/91)) ([93a040c](https://github.com/sidevoice/sidevoice-core/commit/93a040c359d6803bd7a4dc22c78d3e8675c13ec3))
* resume dropped calls and take client messages once ([#88](https://github.com/sidevoice/sidevoice-core/issues/88)) ([e057270](https://github.com/sidevoice/sidevoice-core/commit/e057270a87d06a6ba3b8613a81d40adb69f06b98))
* **room:** tell the agent what the person did not hear, never play it late ([#90](https://github.com/sidevoice/sidevoice-core/issues/90)) ([a277de4](https://github.com/sidevoice/sidevoice-core/commit/a277de48379c2e9d35de35c704fc173dbc13d65c))


### Bug Fixes

* **compat:** check the core against the released Rust connector ([#92](https://github.com/sidevoice/sidevoice-core/issues/92)) ([4a4e311](https://github.com/sidevoice/sidevoice-core/commit/4a4e3114fd7e05aaafa6cc72c60f9acf4cf7ff4c))
* night sweep, room turn admission, unheard notes, replays, no v2 link or SQLite import ([#96](https://github.com/sidevoice/sidevoice-core/issues/96)) ([b158d53](https://github.com/sidevoice/sidevoice-core/commit/b158d5313e4a4849d8c6a368bda0cd4cdf85269f))

## [0.2.1](https://github.com/sidevoice/sidevoice-core/compare/v0.2.0...v0.2.1) (2026-10-06)


### Miscellaneous Chores

* release 0.2.1 with the Linux build for glibc 2.28 ([#83](https://github.com/sidevoice/sidevoice-core/issues/83)) ([3003f66](https://github.com/sidevoice/sidevoice-core/commit/3003f66589de9790a259687769475a0167b153e3))

## [0.2.0](https://github.com/sidevoice/sidevoice-core/compare/v0.1.0...v0.2.0) (2026-10-06)


### Features

* 'native' as a device choice — the client's own engine, outside the page ([08658a8](https://github.com/sidevoice/sidevoice-core/commit/08658a8ac26884135478b0f0f80c7cc6db188611))
* a desktop shell can use this node directly, and pair it with a room ([50ce662](https://github.com/sidevoice/sidevoice-core/commit/50ce6624f2088767ef913484d3f2a8ea4f1f187b))
* add authenticated connector protocol 3 websocket ([#42](https://github.com/sidevoice/sidevoice-core/issues/42)) ([4d6df59](https://github.com/sidevoice/sidevoice-core/commit/4d6df599239602954a3c6ab503c642eeeab5ca12))
* add one-for-one Rust Core MVP and native bundles ([#51](https://github.com/sidevoice/sidevoice-core/issues/51)) ([b41840e](https://github.com/sidevoice/sidevoice-core/commit/b41840e41e3eb81905d285514c7deb35bd8efe57))
* **core:** opt-in pull delivery from the in-memory input journal ([#55](https://github.com/sidevoice/sidevoice-core/issues/55)) ([0a9da38](https://github.com/sidevoice/sidevoice-core/commit/0a9da3879726526b9d24b1ed077d963497fc4ca7))
* **core:** Rust telemetry parity with the Python core ([#68](https://github.com/sidevoice/sidevoice-core/issues/68)) ([88e2f9a](https://github.com/sidevoice/sidevoice-core/commit/88e2f9af45cd692071bf4bbfb40e11eafb40cdb8))
* **core:** the local socket — the app's pairing and the connector link off TCP, launches named, start failures keyed (onboarding R1-a) ([#29](https://github.com/sidevoice/sidevoice-core/issues/29)) ([6cd273a](https://github.com/sidevoice/sidevoice-core/commit/6cd273a8f07a5de930909c2d44b0c1b438f8771c))
* Cursor's conversations — their route, their experimental capabilities, and a chat that cannot take input ([bd79932](https://github.com/sidevoice/sidevoice-core/commit/bd7993283f3d32161b77c0728cf2d51190916dfb))
* device pairing — the node issues the code, requires the token, proves its identity ([fdb9156](https://github.com/sidevoice/sidevoice-core/commit/fdb915665c79035b3b1d26c6f1206056c360dfdb))
* expose host agent management API ([#38](https://github.com/sidevoice/sidevoice-core/issues/38)) ([2710e84](https://github.com/sidevoice/sidevoice-core/commit/2710e8420c8157d21721f3df32adebcbbb346957))
* integrations — one key per provider, the node's, written by the owner and never read back ([8e958d8](https://github.com/sidevoice/sidevoice-core/commit/8e958d8d3bf7b54a18e9c724ac3dc4a4c9c5e5c5))
* integrations — one key per provider, the node's, written by the owner and never read back ([6862adb](https://github.com/sidevoice/sidevoice-core/commit/6862adb05d123b61e01d88eb4d867362e583e1cb))
* **models:** check a model before it takes effect — check clips, provider check, POST /api/models/check ([#25](https://github.com/sidevoice/sidevoice-core/issues/25)) ([f799bbb](https://github.com/sidevoice/sidevoice-core/commit/f799bbbd53ed7c6a1b381cf84f7c38fb8fc66fec))
* **models:** model catalogue v2, validator, reference resolver, GET /api/models/catalog ([#124](https://github.com/sidevoice/sidevoice-core/issues/124) phase 1) ([9be5576](https://github.com/sidevoice/sidevoice-core/commit/9be557682aede05328fa8d07673a96c4d357cfbb))
* **models:** the model catalogue v2, its validator, the reference resolver and GET /api/models/catalog ([14623b7](https://github.com/sidevoice/sidevoice-core/commit/14623b79573f7626c284ed2e060509ab5c2cdeba))
* **settings:** one stage per task — place, model, options, build — dispatched by place ([#124](https://github.com/sidevoice/sidevoice-core/issues/124) phase 2) ([#3](https://github.com/sidevoice/sidevoice-core/issues/3)) ([63f9705](https://github.com/sidevoice/sidevoice-core/commit/63f9705d42d674c7b026df4bdf9c29462c1005fd))
* split the room's server into a pipeline and a control plane ([dee6257](https://github.com/sidevoice/sidevoice-core/commit/dee62577025d84de10f2fa94b9eba866098bb5de))
* the core runs as a node process its connector can supervise ([aff0ae2](https://github.com/sidevoice/sidevoice-core/commit/aff0ae20f668913b17479808378addb6407f3561))
* the microphone over WebRTC, the call socket as the fallback ([3fbc360](https://github.com/sidevoice/sidevoice-core/commit/3fbc3609ff80cbc8f8c3320ab4afdb39563a9a51))
* the node's side of the rendezvous — a link with the room, and the relay it carries ([704e5b6](https://github.com/sidevoice/sidevoice-core/commit/704e5b6659011c476f3b2289772fdf09541d497b))


### Bug Fixes

* a revoked device's open call ends at once; encoded dot segments cannot leave the relayed surface ([fb69407](https://github.com/sidevoice/sidevoice-core/commit/fb694077e85ffe59eddacabd82f872a6bb97b116))
* **core:** restore the imports the server split took from two handlers ([#74](https://github.com/sidevoice/sidevoice-core/issues/74)) ([3b54861](https://github.com/sidevoice/sidevoice-core/commit/3b54861257c6a04cc4d8a9b59110545fb6ba0cd7))
* **core:** Rust call pipeline parity — turn patience, browser heartbeat, idle audio ([#65](https://github.com/sidevoice/sidevoice-core/issues/65)) ([6449e85](https://github.com/sidevoice/sidevoice-core/commit/6449e85378db81edc60fd8ac2240188bdcb1ad67))
* **core:** Rust parity — catalogue assets, server contracts and Spanish messages ([#67](https://github.com/sidevoice/sidevoice-core/issues/67)) ([7fb6da6](https://github.com/sidevoice/sidevoice-core/commit/7fb6da60f0ebe0a569401208f2346312243e7c51))
* **core:** Rust room parity — missed-reply replay, playback timeout, audio grace ([#70](https://github.com/sidevoice/sidevoice-core/issues/70)) ([4ce413e](https://github.com/sidevoice/sidevoice-core/commit/4ce413e189cc0d2d125ffbb18ade7e25f29ba430))
* pre-publication audit — HTTPS-only credentials, explicit cluster trust, minimal discovery ([#6](https://github.com/sidevoice/sidevoice-core/issues/6)) ([92ea496](https://github.com/sidevoice/sidevoice-core/commit/92ea496bdb88cb685c947a8e72489a13676ee158))
* restore Rust Core call and settings route parity ([#54](https://github.com/sidevoice/sidevoice-core/issues/54)) ([b2ae125](https://github.com/sidevoice/sidevoice-core/commit/b2ae125453baa3634b94eefcc49879588e3b6e40))
* **settings:** a device that sends nothing gets English ([c129f4b](https://github.com/sidevoice/sidevoice-core/commit/c129f4b1c1568dd4c24b16ea0474f35493707a7a))
* what the adversarial review confirmed, and a refusal that was only a dropped room ([9265727](https://github.com/sidevoice/sidevoice-core/commit/926572703c9d095c3845a2930315b4bb4ab96ff4))
