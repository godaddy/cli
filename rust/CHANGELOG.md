# Changelog

## [0.4.5](https://github.com/godaddy/cli/compare/v0.4.4...v0.4.5) (2027-01-01)


### Bug Fixes

* **auth:** verify the sign-in response and ID token against GoDaddy's issuer and keys ([#543](https://github.com/godaddy/cli/issues/543)) ([cd34822](https://github.com/godaddy/cli/commit/cd348220c006931e45ee8a0a8ab9ad1f7fe7959d))
* **deps:** update dependencies to clear security advisories ([#541](https://github.com/godaddy/cli/issues/541)) ([eee5975](https://github.com/godaddy/cli/commit/eee597588265ed8952df80717f608b32f5f7ef1d))
* **release:** ship the Apache-2.0 license and third-party notices with each release ([#520](https://github.com/godaddy/cli/issues/520)) ([0fc3bd6](https://github.com/godaddy/cli/commit/0fc3bd6ac0c71a893e7855501668a12b49f4d57a))

## [0.4.4](https://github.com/godaddy/cli/compare/v0.4.3...v0.4.4) (2026-12-28)


### Features

* **appointments:** add beta CLI commands on appointments-client ([#536](https://github.com/godaddy/cli/issues/536)) ([a633e05](https://github.com/godaddy/cli/commit/a633e058d999d7b671763118b9eefe6cdf8737a0))
* **appointments:** add vendored OpenAPI client crate ([#535](https://github.com/godaddy/cli/issues/535)) ([1ebf696](https://github.com/godaddy/cli/commit/1ebf6966dbdaed13e989c13d195a843d8c2df688))


### Bug Fixes

* **output:** show terminal control characters in command output as visible text ([#538](https://github.com/godaddy/cli/issues/538)) ([1ff0eb8](https://github.com/godaddy/cli/commit/1ff0eb83052b5c65b412b6d2b8b9875f6b5772e9))


### Miscellaneous

* **specs:** refresh API catalog ([#532](https://github.com/godaddy/cli/issues/532)) ([61d4f6a](https://github.com/godaddy/cli/commit/61d4f6a7b1efe59e15bbda28647f6568c3216a06))

## [0.4.3](https://github.com/godaddy/cli/compare/v0.4.2...v0.4.3) (2026-12-22)


### Bug Fixes

* **oauth:** downgrade domain connect scopes from defaults ([#530](https://github.com/godaddy/cli/issues/530)) ([ec956c4](https://github.com/godaddy/cli/commit/ec956c4173d2e51dc449eecad50796122bae0d24))

## [0.4.2](https://github.com/godaddy/cli/compare/v0.4.1...v0.4.2) (2026-12-22)


### Features

* **commerce:** add the catalog product list and get commands ([#426](https://github.com/godaddy/cli/issues/426)) ([5c0dace](https://github.com/godaddy/cli/commit/5c0dacecfd8069ea65c3431791f2e2f525fdc9bb))
* **domain:** renew a domain with `domain renewal quote` and `purchase` ([#519](https://github.com/godaddy/cli/issues/519)) ([ee35be4](https://github.com/godaddy/cli/commit/ee35be468f510c14cd6c9b7ee92579c018ffc911))

## [0.4.1](https://github.com/godaddy/cli/compare/v0.4.0...v0.4.1) (2026-12-17)


### Features

* **commerce:** add commerce store create --sandbox ([#494](https://github.com/godaddy/cli/issues/494)) ([cb87110](https://github.com/godaddy/cli/commit/cb871108da09f4925250da76e8dad90fb8f06153))


### Bug Fixes

* **shopping:** show catalog highlights in search results ([#523](https://github.com/godaddy/cli/issues/523)) ([4b593ce](https://github.com/godaddy/cli/commit/4b593ce8ee3b4c5c06c4a870dfcda1200df12549))


### Documentation

* **hosting:** write the WordPress and GraphQL guide steps as one sentence each ([#517](https://github.com/godaddy/cli/issues/517)) ([a198877](https://github.com/godaddy/cli/commit/a198877659a1e51b0fb7544543bbdd9786c23972))

## [0.4.0](https://github.com/godaddy/cli/compare/v0.3.8...v0.4.0) (2026-12-16)


### ⚠ BREAKING CHANGES

* **api:** `gddy api call <operation-id>` now sends the operation's own HTTP method instead of GET, so a call that left `--method` off and used to read can now change data. A `--method` that differs from the operation's is rejected. To send a different method, call the request path with `--method`. A malformed `--method` now exits with code 2 and a plain-text usage message instead of a JSON validation error. See `gddy guide upgrades`, section "0.3 to 0.4".
* **hosting:** gddy api call omits metadata.args and metadata.effective_args for literal paths and calls with request data. Update scripts to use the inputs they pass to the command.

### Features

* **auth:** add scope shortcuts and --only-scopes support ([#465](https://github.com/godaddy/cli/issues/465)) ([99a4c26](https://github.com/godaddy/cli/commit/99a4c26735572df3bb81caf06aedfff885408326))
* **domain-connect:** ask template questions in plain words and add --advanced ([#510](https://github.com/godaddy/cli/issues/510)) ([360195e](https://github.com/godaddy/cli/commit/360195e0fd174fc46bfc0e551ad856f994f07181))
* **hosting:** add managed WordPress commands ([#505](https://github.com/godaddy/cli/issues/505)) ([b8e4686](https://github.com/godaddy/cli/commit/b8e4686d74a2069f547e0fbf14259ad4faa9bbe7))
* **platform:** preview prepared app releases with dry-run ([#514](https://github.com/godaddy/cli/issues/514)) ([3925e5b](https://github.com/godaddy/cli/commit/3925e5b34ba85733fccb3fe4aa0eb2afda6fab68))


### Bug Fixes

* **api:** call an operation by ID without --method ([#502](https://github.com/godaddy/cli/issues/502)) ([5f7666d](https://github.com/godaddy/cli/commit/5f7666dcae1b9d523e062f7b16d780e325db1686))


### Documentation

* **api:** close the code span in the api call table row ([#516](https://github.com/godaddy/cli/issues/516)) ([9291aa2](https://github.com/godaddy/cli/commit/9291aa29b06cea3e94b3ae62a810384e2ba0c28b))
* **auth:** replace 'such as' in the scope help ([#512](https://github.com/godaddy/cli/issues/512)) ([b1606a8](https://github.com/godaddy/cli/commit/b1606a829b004359164bc8766ef115e7e687ac61))
* **domain-connect:** write the draft and check section as a procedure ([#513](https://github.com/godaddy/cli/issues/513)) ([a997f31](https://github.com/godaddy/cli/commit/a997f31d7d3385fbc66dd4c84ade50dad5e48830))
* **hosting:** write the hosting guide tasks as procedures ([#487](https://github.com/godaddy/cli/issues/487)) ([7f8e56f](https://github.com/godaddy/cli/commit/7f8e56f129d00dfaa09b37260e54489c7f9dbad7))
* remove command lists that repeat the Commands section in help ([#496](https://github.com/godaddy/cli/issues/496)) ([02e47f9](https://github.com/godaddy/cli/commit/02e47f99190c91fb2609eb28dc19693c16b079d7))
* use one placeholder style in the CLI guides ([#499](https://github.com/godaddy/cli/issues/499)) ([5bcc179](https://github.com/godaddy/cli/commit/5bcc179eda9137c5550034006121f863ff6d04a8))


### Miscellaneous

* **specs:** refresh API catalog ([#508](https://github.com/godaddy/cli/issues/508)) ([371042c](https://github.com/godaddy/cli/commit/371042c888aa987b65d2064b814dfa194c834253))


### Tests

* **domain-connect:** expect the IPv4 label in the record type list ([#511](https://github.com/godaddy/cli/issues/511)) ([6eb7c7f](https://github.com/godaddy/cli/commit/6eb7c7f136c83da476f93c6e3487105966c309a8))

## [0.3.8](https://github.com/godaddy/cli/compare/v0.3.7...v0.3.8) (2026-12-15)


### Features

* **hosting:** show osSpec and controlPanel in vps get ([#506](https://github.com/godaddy/cli/issues/506)) ([0b3cfac](https://github.com/godaddy/cli/commit/0b3cfac03cb0d4413d39cd683af8ea9807a90a93))

## [0.3.7](https://github.com/godaddy/cli/compare/v0.3.6...v0.3.7) (2026-12-15)


### Features

* **commerce:** add the store get, use, current and clear commands ([#423](https://github.com/godaddy/cli/issues/423)) ([ffd29f0](https://github.com/godaddy/cli/commit/ffd29f0c20691d80b6e11608d5d27ab22ba7b2a8))
* **hosting:** release vps commands and make vps errors clearer ([#504](https://github.com/godaddy/cli/issues/504)) ([1b2fce0](https://github.com/godaddy/cli/commit/1b2fce0d7f347ae84103956fb381535a1ea35929))


### Documentation

* **shopping:** write the shopping guide tasks as procedures ([#491](https://github.com/godaddy/cli/issues/491)) ([c73f962](https://github.com/godaddy/cli/commit/c73f9621f2662569f46380e6c92faaddd4e1dadc))


### Miscellaneous

* **commerce:** add the catalog GraphQL client ([#424](https://github.com/godaddy/cli/issues/424)) ([5186182](https://github.com/godaddy/cli/commit/51861823d60a80a8a02bbcd52218ab53ae22c628))

## [0.3.6](https://github.com/godaddy/cli/compare/v0.3.5...v0.3.6) (2026-12-10)


### Bug Fixes

* **hosting:** explain the 501 from subscription list for WordPress ([#497](https://github.com/godaddy/cli/issues/497)) ([7a868aa](https://github.com/godaddy/cli/commit/7a868aa61f7aa5488eaa1cbda7019d31612348c4))


### Documentation

* **api:** write the API guide tasks as procedures ([#489](https://github.com/godaddy/cli/issues/489)) ([fdfa84f](https://github.com/godaddy/cli/commit/fdfa84f1d781247fe53ef39c7dc24ac233c3fa01))
* **auth:** write the auth guide tasks as procedures ([#486](https://github.com/godaddy/cli/issues/486)) ([fe26622](https://github.com/godaddy/cli/commit/fe266226ad9699d3e1e19856d4b4b5fc4d52fe4d))
* **domain:** write the domain guide tasks as procedures ([#490](https://github.com/godaddy/cli/issues/490)) ([dc592b9](https://github.com/godaddy/cli/commit/dc592b90578d070150e069cb4d557a8aaa8e4480))

## [0.3.5](https://github.com/godaddy/cli/compare/v0.3.4...v0.3.5) (2026-12-09)


### Features

* **domain-connect:** add template create and guide users through a template's records ([#473](https://github.com/godaddy/cli/issues/473)) ([c117ea0](https://github.com/godaddy/cli/commit/c117ea01a2e8af76a2deb9108c88dafdce74684f))


### Bug Fixes

* **hosting:** send a body with VPS power actions, ask for write scope later ([#493](https://github.com/godaddy/cli/issues/493)) ([3eeabd1](https://github.com/godaddy/cli/commit/3eeabd1369bef7b3a476e915531f605d1a0fb43f))


### Documentation

* add Related sections to the purchase, settings and shopping guides ([#483](https://github.com/godaddy/cli/issues/483)) ([3f25d2d](https://github.com/godaddy/cli/commit/3f25d2d0842be93739663bf4fc2974cfd0de5347))
* add the list pattern and a rule against spaced dashes ([#482](https://github.com/godaddy/cli/issues/482)) ([a978dcd](https://github.com/godaddy/cli/commit/a978dcd234ef33f16106750bf7af34d238e1d352))
* **api:** fix style findings in the API and platform help text ([#476](https://github.com/godaddy/cli/issues/476)) ([fdbdaa0](https://github.com/godaddy/cli/commit/fdbdaa0b459e4052256c4d41ae58a9b36536157b))
* **db:** fix style findings in the help text ([#479](https://github.com/godaddy/cli/issues/479)) ([43b0881](https://github.com/godaddy/cli/commit/43b08813b8c70c1d43164c100971da0a33333bc0))
* **dns:** write the DNS guide tasks as procedures ([#485](https://github.com/godaddy/cli/issues/485)) ([2c9be81](https://github.com/godaddy/cli/commit/2c9be81b6221724475944624396e8da0b7776306))
* **domain-connect:** fix style findings in the help text ([#472](https://github.com/godaddy/cli/issues/472)) ([01851ce](https://github.com/godaddy/cli/commit/01851cedc660d85fbfe2153df94e3bc42f653f0c))
* **domain:** fix style findings in the domain and DNS help text ([#475](https://github.com/godaddy/cli/issues/475)) ([d25f4be](https://github.com/godaddy/cli/commit/d25f4beb66fdcefeefc04c989771b04f84a6ee13))
* **email:** fix style findings in the help text ([#478](https://github.com/godaddy/cli/issues/478)) ([0e286f1](https://github.com/godaddy/cli/commit/0e286f165aee7c22ee2e73b376bbd794bb347f61))
* fix style findings in the shared and remaining help text ([#480](https://github.com/godaddy/cli/issues/480)) ([db378b5](https://github.com/godaddy/cli/commit/db378b5dc4b615d82841a9077f0c18381ccbf9d8))
* **hosting:** fix style findings in the help text ([#474](https://github.com/godaddy/cli/issues/474)) ([8ec9b57](https://github.com/godaddy/cli/commit/8ec9b574284e53d6793295d13bebb5718b0bffd1))
* **platform:** write the platform guide tasks as procedures ([#488](https://github.com/godaddy/cli/issues/488)) ([dcc60ec](https://github.com/godaddy/cli/commit/dcc60ec2faaea69ae80a10789d6778f683ebfedb))
* **shopping:** fix style findings in the help text ([#477](https://github.com/godaddy/cli/issues/477)) ([4d02e02](https://github.com/godaddy/cli/commit/4d02e02319590da65e2c0ad6afdc316525232263))


### Miscellaneous

* **api-catalog:** read the App Registry schema from the published platform spec ([#454](https://github.com/godaddy/cli/issues/454)) ([a62e860](https://github.com/godaddy/cli/commit/a62e860607cb3c30a3f26ffae8507011b487d8bd))

## [0.3.4](https://github.com/godaddy/cli/compare/v0.3.3...v0.3.4) (2026-12-07)


### Features

* **hosting:** add vps list, get, start, stop and restart ([#428](https://github.com/godaddy/cli/issues/428)) ([7aea702](https://github.com/godaddy/cli/commit/7aea702d69a8b9dc0ec8968a887717fa485fa24b))


### Bug Fixes

* **deps:** update serde_json to 1.0.157 ([#466](https://github.com/godaddy/cli/issues/466)) ([0eb98b7](https://github.com/godaddy/cli/commit/0eb98b7a294ff3e049b53099a07ea98a67509949))


### Documentation

* **email:** fix passive voice and semicolons in the email guide ([#450](https://github.com/godaddy/cli/issues/450)) ([7056fd2](https://github.com/godaddy/cli/commit/7056fd2d2dea9ff8e364c614ddcb50fae9cbbfa6))
* **platform:** fix style findings in the platform guides ([#449](https://github.com/godaddy/cli/issues/449)) ([4b70e18](https://github.com/godaddy/cli/commit/4b70e18b2d4ffb15f739cdcf007549843a1135a7))
* **shopping:** fix style findings in the shopping guide ([#453](https://github.com/godaddy/cli/issues/453)) ([144fa62](https://github.com/godaddy/cli/commit/144fa626daab2bdae265ed201178f4333744e965))

## [0.3.3](https://github.com/godaddy/cli/compare/v0.3.2...v0.3.3) (2026-12-04)


### Documentation

* **api:** fix style findings in the API guides ([#448](https://github.com/godaddy/cli/issues/448)) ([17cbd83](https://github.com/godaddy/cli/commit/17cbd83d21846b1041744bcce0123446d6af497d))
* **auth:** fix style findings in the authentication guide ([#447](https://github.com/godaddy/cli/issues/447)) ([424a5cf](https://github.com/godaddy/cli/commit/424a5cfa33bff5ba90e7a2b53df06d902e60396f))
* **dns:** fix style findings in the dns guide ([#442](https://github.com/godaddy/cli/issues/442)) ([21083ef](https://github.com/godaddy/cli/commit/21083ef86c06e1a2b3a909c51ca0269412147fdb))
* **dns:** fix the remaining passive voice in the DNS guide ([#455](https://github.com/godaddy/cli/issues/455)) ([b3024f5](https://github.com/godaddy/cli/commit/b3024f501ca8b59c13aba69ad42d0366394581be))
* **domain:** fix style findings in the domain guides ([#441](https://github.com/godaddy/cli/issues/441)) ([2e33d89](https://github.com/godaddy/cli/commit/2e33d8952bec7fbfdd3c741f346021e572a596c2))
* **email:** fix style findings in the email guide ([#388](https://github.com/godaddy/cli/issues/388)) ([cf7d1c9](https://github.com/godaddy/cli/commit/cf7d1c9699bcd75b1d0c43c4b490f16d07b624fb))
* **hosting:** fix passive voice in the hosting guides ([#452](https://github.com/godaddy/cli/issues/452)) ([4a18e77](https://github.com/godaddy/cli/commit/4a18e77adedc76ecfae9fd71ea2f267d0cbd7a54))
* **update:** fix passive voice in the upgrade guide ([#451](https://github.com/godaddy/cli/issues/451)) ([8197d0c](https://github.com/godaddy/cli/commit/8197d0cf88f302e6ff29313c82c1b12f8721f9af))

## [0.3.2](https://github.com/godaddy/cli/compare/v0.3.1...v0.3.2) (2026-12-01)


### Bug Fixes

* **dns:** look up SRV and TLSA write conflicts at the composed owner ([#431](https://github.com/godaddy/cli/issues/431)) ([e9d7ea6](https://github.com/godaddy/cli/commit/e9d7ea69c8f0eb03bf0fc2b1f939fcfe946a0242))

## [0.3.1](https://github.com/godaddy/cli/compare/v0.3.0...v0.3.1) (2026-11-30)


### Features

* **domain-connect:** add template init, validate and submit commands ([#404](https://github.com/godaddy/cli/issues/404)) ([0535092](https://github.com/godaddy/cli/commit/053509298c68c44812d63fd9feb77a11b12a0429))


### Documentation

* **hosting:** distinguish Web Hosting from Airo in --help and the gddy skill ([#429](https://github.com/godaddy/cli/issues/429)) ([33419d7](https://github.com/godaddy/cli/commit/33419d7f6f485cd8990a819af03b4e4a22936a4a))


### Miscellaneous

* **commerce:** add the generated commerce-client crate and spec pipeline ([#403](https://github.com/godaddy/cli/issues/403)) ([99f2f1b](https://github.com/godaddy/cli/commit/99f2f1b2682cc1520f7ee39ef2b647e4f8669bc0))
* **commerce:** add the per-environment store selection and store id resolution ([#411](https://github.com/godaddy/cli/issues/411)) ([1ab1f0a](https://github.com/godaddy/cli/commit/1ab1f0aaf6dbc14e0da514450fbe2c24454e1706))
* **commerce:** add the v1 store read to the generated client ([#418](https://github.com/godaddy/cli/issues/418)) ([5f49431](https://github.com/godaddy/cli/commit/5f49431d28f2061b24703e384319dc54290642c2))
* **commerce:** vendor the catalog-products GraphQL schema without deprecated nodes ([#407](https://github.com/godaddy/cli/issues/407)) ([5fe02c9](https://github.com/godaddy/cli/commit/5fe02c9ee1937f7f088674e5d2b1c559afa76868))

## [0.3.0](https://github.com/godaddy/cli/compare/v0.2.42...v0.3.0) (2026-11-24)


### ⚠ BREAKING CHANGES

* **dns:** make dry runs and real writes report the same records ([#383](https://github.com/godaddy/cli/issues/383))

### Features

* **dns:** add `dns export` and `dns import` ([#408](https://github.com/godaddy/cli/issues/408)) ([53f9d47](https://github.com/godaddy/cli/commit/53f9d47dda3b38e9ff33fe1ec2cd6d1abf982bee))
* **dns:** let add and set take a different priority, tag or port for each --data value ([#386](https://github.com/godaddy/cli/issues/386)) ([9db0bba](https://github.com/godaddy/cli/commit/9db0bbafbe1cbf57b6a3e60ee1ccb34b6c2c9f9b))
* **hosting:** support Node.js apps hosted on Airo App Builder ([#419](https://github.com/godaddy/cli/issues/419)) ([94e7e1f](https://github.com/godaddy/cli/commit/94e7e1fe82dabf1b6b9c1bb8558a28a941b41868))


### Bug Fixes

* **dns:** make dry runs and real writes report the same records ([#383](https://github.com/godaddy/cli/issues/383)) ([53172c0](https://github.com/godaddy/cli/commit/53172c01ca17792f59087e0338bd61e8986fc487))
* **dns:** report DNS failures with stable error codes and reject flags a record type ignores ([#395](https://github.com/godaddy/cli/issues/395)) ([b1c673c](https://github.com/godaddy/cli/commit/b1c673ce5e89d650f1f4901a8c3dcd0b05d58d62))


### Documentation

* **api:** split the GraphQL commands into their own guide ([#401](https://github.com/godaddy/cli/issues/401)) ([84d94f7](https://github.com/godaddy/cli/commit/84d94f780f8cf7582b3b5ce9c19ce8f341f36c49))
* **platform:** rework gotchas and validation sections of the settings guide ([#414](https://github.com/godaddy/cli/issues/414)) ([0e5db36](https://github.com/godaddy/cli/commit/0e5db3630596a7b93409b02b66dd4e47c5488a1b))

## [0.2.42](https://github.com/godaddy/cli/compare/v0.2.41...v0.2.42) (2026-11-23)


### Features

* **update:** add an upgrades guide and suggest it after a breaking update ([#400](https://github.com/godaddy/cli/issues/400)) ([5f0feee](https://github.com/godaddy/cli/commit/5f0feee9d4ebc40629873a37245f5377e1e98dee))


### Bug Fixes

* **deps:** bump url to 2.5.9 to resolve RUSTSEC-2026-0592 ([#413](https://github.com/godaddy/cli/issues/413)) ([23bfab3](https://github.com/godaddy/cli/commit/23bfab34ed20f88b41da9930f33522499d7a0bb6))


### Documentation

* align the merged guides with the new guide patterns ([#397](https://github.com/godaddy/cli/issues/397)) ([cdb8c44](https://github.com/godaddy/cli/commit/cdb8c4443f84e724bb7ce9546f36cfa6dea101a1))
* **api:** fix style findings in the API explorer guide ([#392](https://github.com/godaddy/cli/issues/392)) ([ecefb42](https://github.com/godaddy/cli/commit/ecefb424ada8d7f5a291924e41c4ff8902e2dcef))
* **hosting:** fix style findings in the hosting guides ([#390](https://github.com/godaddy/cli/issues/390)) ([e4aa782](https://github.com/godaddy/cli/commit/e4aa782749baf4e1d15ee3a26761a02d7531ee77))
* **platform:** fix style findings in the platform guides ([#393](https://github.com/godaddy/cli/issues/393)) ([5597f4b](https://github.com/godaddy/cli/commit/5597f4bca450c22c91f867a2ac58b47e59b88508))

## [0.2.41](https://github.com/godaddy/cli/compare/v0.2.40...v0.2.41) (2026-11-20)


### Features

* **hosting:** release Managed WordPress by removing the hosting-mhwp flag ([#402](https://github.com/godaddy/cli/issues/402)) ([cd6a5c5](https://github.com/godaddy/cli/commit/cd6a5c5612be5e31cbf304b0296926b18c34561f))


### Documentation

* **domain:** fix style findings in the domain guides ([#391](https://github.com/godaddy/cli/issues/391)) ([dbfaa81](https://github.com/godaddy/cli/commit/dbfaa81090f0c328e542301307b5ce8993b3d8ff))

## [0.2.40](https://github.com/godaddy/cli/compare/v0.2.39...v0.2.40) (2026-11-19)


### Features

* **dns:** show priority, port, service and protocol in listings, delete previews and set results ([#379](https://github.com/godaddy/cli/issues/379)) ([e6a7346](https://github.com/godaddy/cli/commit/e6a7346c403654964e6218626893de04093e603b))
* **platform-app:** set an application's distribution type on init and update ([#372](https://github.com/godaddy/cli/issues/372)) ([44a23dd](https://github.com/godaddy/cli/commit/44a23ddf9119cd21a8625451623c0c550c9d177f))

## [0.2.39](https://github.com/godaddy/cli/compare/v0.2.38...v0.2.39) (2026-11-18)


### Features

* **shopping:** buy domain names through shopping checkout ([#387](https://github.com/godaddy/cli/issues/387)) ([046162f](https://github.com/godaddy/cli/commit/046162f0c40a26e7e7a1d226e63b783dc7444afc))


### Bug Fixes

* **hosting:** reuse the create request when hosting app create runs again ([#382](https://github.com/godaddy/cli/issues/382)) ([23f4057](https://github.com/godaddy/cli/commit/23f4057e4edf52e87a1f466b008ddc069377a764))


### Documentation

* **dns:** fix style findings in the DNS guide ([#377](https://github.com/godaddy/cli/issues/377)) ([2b7fa4e](https://github.com/godaddy/cli/commit/2b7fa4e2502cc64c89e30d5d42f24c75a780a72d))
* **pat:** fix style findings in the authentication guide ([#380](https://github.com/godaddy/cli/issues/380)) ([577805a](https://github.com/godaddy/cli/commit/577805adbe0df50600e6df339477db0d158b823a))

## [0.2.38](https://github.com/godaddy/cli/compare/v0.2.37...v0.2.38) (2026-11-16)


### Features

* **auth:** show a tighter default set of columns in auth status and auth login ([#362](https://github.com/godaddy/cli/issues/362)) ([bf14311](https://github.com/godaddy/cli/commit/bf14311e8e68f662476a54d73df1e860fcf2fd6a))


### Bug Fixes

* **deps:** update dependencies flagged by cargo audit ([#374](https://github.com/godaddy/cli/issues/374)) ([3bc01ad](https://github.com/godaddy/cli/commit/3bc01ad1d6c4397ba7c30c6781f010648276f6f5))
* **dns:** replace records in place with dns set and confirm the final result ([#359](https://github.com/godaddy/cli/issues/359)) ([f10b2c4](https://github.com/godaddy/cli/commit/f10b2c4ef78fa91c97e791a2ad8e5a1bba3176f1))
* **scanner:** trust non production GoDaddy domains in SEC112 ([#373](https://github.com/godaddy/cli/issues/373)) ([4e46dca](https://github.com/godaddy/cli/commit/4e46dcad8b581b3302c2b20009ba457d73847b82))


### Documentation

* **hosting:** remove the colon from two guide summaries ([#370](https://github.com/godaddy/cli/issues/370)) ([1d06513](https://github.com/godaddy/cli/commit/1d0651396f813303c3c537f333b7cf338259f606))
* **shopping:** fix style findings in the shopping guide ([#376](https://github.com/godaddy/cli/issues/376)) ([2c578ca](https://github.com/godaddy/cli/commit/2c578ca79fce9a0246f2d4e7d8c00d6063e26d10))

## [0.2.37](https://github.com/godaddy/cli/compare/v0.2.36...v0.2.37) (2026-11-10)


### Features

* **domain:** suggest domains without a search phrase ([#368](https://github.com/godaddy/cli/issues/368)) ([0140fa2](https://github.com/godaddy/cli/commit/0140fa2acba6a50baabed1585a2407fdebc59d1a))
* **shopping:** suggest the next step after checkout get and other shopping commands ([#366](https://github.com/godaddy/cli/issues/366)) ([72f25e8](https://github.com/godaddy/cli/commit/72f25e8ac1b533424d1c8070c240b203fdceef04))

## [0.2.36](https://github.com/godaddy/cli/compare/v0.2.35...v0.2.36) (2026-11-05)


### Features

* **platform-app:** explain when developer onboarding isn't available for an account ([#364](https://github.com/godaddy/cli/issues/364)) ([8c59811](https://github.com/godaddy/cli/commit/8c59811bc0e7e80e5a266959e6729ea0f56eef73))


### Bug Fixes

* **dns:** find SRV and TLSA records by name in dns list, set and delete ([#360](https://github.com/godaddy/cli/issues/360)) ([096f8a2](https://github.com/godaddy/cli/commit/096f8a267dbb9a4ac9356e1b35f2b28b898161ad))

## [0.2.35](https://github.com/godaddy/cli/compare/v0.2.34...v0.2.35) (2026-11-05)


### Features

* **hosting:** add app publish and unpublish for WordPress sites ([#356](https://github.com/godaddy/cli/issues/356)) ([3e7f9ed](https://github.com/godaddy/cli/commit/3e7f9ed28a24889097d7197bfdd7375d37c0ae06))
* **hosting:** support WordPress sites in app update, app delete and runtime get ([#363](https://github.com/godaddy/cli/issues/363)) ([4574bc6](https://github.com/godaddy/cli/commit/4574bc6390b886093246e8fa1ff9f58089d463ac))


### Bug Fixes

* **api-catalog:** resync specs and keep constraints that sit beside a $ref ([#357](https://github.com/godaddy/cli/issues/357)) ([e58f966](https://github.com/godaddy/cli/commit/e58f9668256aa64ff8e04edd7dfb1c1517524feb))

## [0.2.34](https://github.com/godaddy/cli/compare/v0.2.33...v0.2.34) (2026-11-02)


### Features

* **config:** add gddy config with punycode and currency preferences ([#336](https://github.com/godaddy/cli/issues/336)) ([e7b047b](https://github.com/godaddy/cli/commit/e7b047b45f8965f645dc0e9c6c7f6c53fa372eb6))
* **platform-app:** add `app onboard` and explain accounts that haven't finished developer setup ([#343](https://github.com/godaddy/cli/issues/343)) ([7a01f77](https://github.com/godaddy/cli/commit/7a01f773efc33204d4129e00c7998fd9aad468a3))


### Bug Fixes

* **dns:** change a retained record's TTL by delete-then-create in dns set ([#352](https://github.com/godaddy/cli/issues/352)) ([46a97c5](https://github.com/godaddy/cli/commit/46a97c583f4eca5a2241c7ea440482c278a091f1))


### Documentation

* **domain:** add domain-settings guide for owned-domain management [GDDEVPLAT-481] ([#353](https://github.com/godaddy/cli/issues/353)) ([fcba0b8](https://github.com/godaddy/cli/commit/fcba0b8fcf6c49f43f0e43adaa5d99ef9be29d95))

## [0.2.33](https://github.com/godaddy/cli/compare/v0.2.32...v0.2.33) (2026-11-02)


### Features

* **platform:** send manifest feature dependencies on app release. ([#351](https://github.com/godaddy/cli/issues/351)) ([5427df3](https://github.com/godaddy/cli/commit/5427df3b48df9c5d87a36827b825a92384081b9d))


### Bug Fixes

* **domain:** label renewal prices as auto-renewal prices ([#341](https://github.com/godaddy/cli/issues/341)) ([cad8a4d](https://github.com/godaddy/cli/commit/cad8a4d84ecaf2c50c6c96de3723ea5436ccdf3f))
* **hosting:** mark app-type and hosting-product as required in help. ([77b824a](https://github.com/godaddy/cli/commit/77b824af7a66ba650ced77a2f6d671e78c12673f))
* **update:** show the update notice to scripts and AI assistants ([#346](https://github.com/godaddy/cli/issues/346)) ([4763cee](https://github.com/godaddy/cli/commit/4763ceee25bf01edb394eeedfd730675a06cb30d))

## [0.2.32](https://github.com/godaddy/cli/compare/v0.2.31...v0.2.32) (2026-10-23)


### Features

* **domain:** accept and show internationalized domain names ([#331](https://github.com/godaddy/cli/issues/331)) ([8313527](https://github.com/godaddy/cli/commit/8313527ab7ce9d44b81f2d56d2d444706678376c))
* **domain:** add auto-renew and transfer-lock set commands [GDDEVPLAT-320] ([#348](https://github.com/godaddy/cli/issues/348)) ([841c7a0](https://github.com/godaddy/cli/commit/841c7a065cd5268f8ce8ba92428816e0ac7284f8))


### Bug Fixes

* **domain:** say quoted prices exclude taxes and fees, and show the order after purchase [GDDEVPLAT-389] ([#349](https://github.com/godaddy/cli/issues/349)) ([9671f97](https://github.com/godaddy/cli/commit/9671f970b1cb13fe0e02ce7b129d15a1cbfb8f98))
* **shopping:** preserve API payment descriptions ([#347](https://github.com/godaddy/cli/issues/347)) ([6aa32df](https://github.com/godaddy/cli/commit/6aa32dff2b33e714a4683cc12d3f2ed941506f82))

## [0.2.31](https://github.com/godaddy/cli/compare/v0.2.30...v0.2.31) (2026-10-21)


### Features

* **api:** add App Registry to the browsable API catalog [DEVEX-1173] ([#325](https://github.com/godaddy/cli/issues/325)) ([9815ba1](https://github.com/godaddy/cli/commit/9815ba1c64d1dcc2bb76c85aacca46967a1a5c59))
* **platform-app:** convert App Registry GraphQL client to a spec-generated client ([#282](https://github.com/godaddy/cli/issues/282)) ([9442ee0](https://github.com/godaddy/cli/commit/9442ee0e3c434a40c264b21858dfdc38ebc2a032))


### Bug Fixes

* **api:** stop listing operations marked private in the API catalog ([#339](https://github.com/godaddy/cli/issues/339)) ([a6abc15](https://github.com/godaddy/cli/commit/a6abc1537494c66d5b544cf1a1217345a5637817))
* **hosting:** make it easier for agents to buy a hosting plan before publishing Node.js apps ([#332](https://github.com/godaddy/cli/issues/332)) ([246d6f6](https://github.com/godaddy/cli/commit/246d6f66404f63d315510af7d6ce4fc309dbac6d))
* **hosting:** show subscription list as a table and keep its totals independent of --limit ([#342](https://github.com/godaddy/cli/issues/342)) ([096f4c2](https://github.com/godaddy/cli/commit/096f4c2a57571d3caf29a7c5d5f49f94051cfc3e))


### Miscellaneous

* **platform-app:** add the generated App Registry GraphQL client crate [DEVEX-1173] ([#326](https://github.com/godaddy/cli/issues/326)) ([beb920e](https://github.com/godaddy/cli/commit/beb920e461e589ace043da17b7ff65f7aa2e7cd1))

## [0.2.30](https://github.com/godaddy/cli/compare/v0.2.29...v0.2.30) (2026-10-20)


### Features

* **db:** add --product wordpress to db tunnel for Managed WordPress ([#312](https://github.com/godaddy/cli/issues/312)) ([8f3841b](https://github.com/godaddy/cli/commit/8f3841bc46d2c4c2bf714757f0740e300a3d0dec))
* **http:** report the kind of caller to GoDaddy services and unify HTTP client setup [DEVEX-1150] ([#334](https://github.com/godaddy/cli/issues/334)) ([4d31249](https://github.com/godaddy/cli/commit/4d31249d9f554e1e2d0fea8fd98b17ffe561bb2f))


### Bug Fixes

* **deps:** distrust revoked emSign intermediates in TLS dependencies ([#337](https://github.com/godaddy/cli/issues/337)) ([8f42d51](https://github.com/godaddy/cli/commit/8f42d51fc0889e43c6b176390a080d41e03fee50))
* **deps:** remove unmaintained serde_yaml and unsafe-libyaml ([#335](https://github.com/godaddy/cli/issues/335)) ([bdf895f](https://github.com/godaddy/cli/commit/bdf895f6a5141084e1518be25c32483474c91ebb))
* **deps:** update zip to 9.0 to address three security advisories ([#333](https://github.com/godaddy/cli/issues/333)) ([3c05cab](https://github.com/godaddy/cli/commit/3c05cab359f2510e5aad5fd32d259aa0d6b3994d))


### Code Refactoring

* **auth:** declare each OAuth scope in a single list ([#329](https://github.com/godaddy/cli/issues/329)) ([8b1404d](https://github.com/godaddy/cli/commit/8b1404d416b192c121cc727ec4c2eaa79bdca58a))

## [0.2.29](https://github.com/godaddy/cli/compare/v0.2.28...v0.2.29) (2026-10-14)


### Bug Fixes

* **api-catalog:** resync spec drift with the latest Domains, Customers and Bulk Operations APIs ([#321](https://github.com/godaddy/cli/issues/321)) ([d890a78](https://github.com/godaddy/cli/commit/d890a78364b0d7a4d6bab459cbad012460d3d1f4))
* **deps:** update rustls to 0.23.46 to address four TLS security advisories ([#328](https://github.com/godaddy/cli/issues/328)) ([cbe9a0a](https://github.com/godaddy/cli/commit/cbe9a0a34d4ce1eef388eb578568505723738a38))
* **domain:** fail quote when it can't be saved for purchase ([#324](https://github.com/godaddy/cli/issues/324)) ([89d8090](https://github.com/godaddy/cli/commit/89d8090acdc4bca00ce1b9af1fc850e1de1ea215))
* **shopping:** include extra catalog metadata fields in JSON output ([#323](https://github.com/godaddy/cli/issues/323)) ([c85ec66](https://github.com/godaddy/cli/commit/c85ec66aa8f919cef8052a50fb152f2c44af4cd6))

## [0.2.28](https://github.com/godaddy/cli/compare/v0.2.27...v0.2.28) (2026-10-12)


### Features

* **auth:** request a product-area scope bundle at login, step up only for sensitive scopes ([#317](https://github.com/godaddy/cli/issues/317)) ([cea21f5](https://github.com/godaddy/cli/commit/cea21f57f054620f134674288f5a648aa9a54f28))
* **auth:** upgrade cli-engine to 0.10.1; log in with an ephemeral callback port and OIDC scopes ([#314](https://github.com/godaddy/cli/issues/314)) ([b30e3a1](https://github.com/godaddy/cli/commit/b30e3a1d985b12e2f188249250d2fadf4eb14b94))


### Bug Fixes

* **deps:** update quinn-proto and chacha20 to clear security advisories ([#318](https://github.com/godaddy/cli/issues/318)) ([306c921](https://github.com/godaddy/cli/commit/306c9210ec9a32e9f11b7c8012d813d51ab8147f))

## [0.2.27](https://github.com/godaddy/cli/compare/v0.2.26...v0.2.27) (2026-10-12)


### Bug Fixes

* **api:** reject --field/--param on a non-object request body ([#315](https://github.com/godaddy/cli/issues/315)) ([51056a2](https://github.com/godaddy/cli/commit/51056a23e1f5e0c7655ee58e09acc9cb3ecc0e0f))
* **output:** keep key columns visible on narrow terminals ([#311](https://github.com/godaddy/cli/issues/311)) ([a8ada02](https://github.com/godaddy/cli/commit/a8ada0255dd81dfecaaa5ebfb8f13972d9b92541))

## [0.2.26](https://github.com/godaddy/cli/compare/v0.2.25...v0.2.26) (2026-10-08)


### Features

* **db:** mint tunnel token via product-prefixed app id, add --product ([4822eea](https://github.com/godaddy/cli/commit/4822eea3c8af6cfacac5b27952b7bc8be743b7fd))
* **db:** mint tunnel token via product-prefixed app id, add --product ([3bf7dbe](https://github.com/godaddy/cli/commit/3bf7dbeb68ca1ce8fb23c8ddb072f7c5467a56f4))
* **email:** convert Email API client to a spec-generated (progenitor) client ([#280](https://github.com/godaddy/cli/issues/280)) ([7cc2dbb](https://github.com/godaddy/cli/commit/7cc2dbbe10749e6fbe8c3351e9da0b8e9d92fa5d))
* **platform:** add native Android extension support behind the native-apps flag ([#296](https://github.com/godaddy/cli/issues/296)) ([65888d4](https://github.com/godaddy/cli/commit/65888d416aa6bd159246949f6e2e438a6522a30a))


### Bug Fixes

* **dns:** pair retained values before position in the set plan ([#257](https://github.com/godaddy/cli/issues/257)) ([27a408b](https://github.com/godaddy/cli/commit/27a408b02f2327989874228022ecf59284505c7b))

## [0.2.25](https://github.com/godaddy/cli/compare/v0.2.24...v0.2.25) (2026-10-01)


### Features

* **pat:** add gddy pat create to open the Developer Portal ([#306](https://github.com/godaddy/cli/issues/306)) ([354f3b8](https://github.com/godaddy/cli/commit/354f3b8d0fa5afa89ec462a9eb781359e68204c7))


### Bug Fixes

* **cli:** standardize noun pluralization and add plural aliases ([#305](https://github.com/godaddy/cli/issues/305)) ([0f679bd](https://github.com/godaddy/cli/commit/0f679bd15ee04b4475662115059161a0a2c506e8))

## [0.2.24](https://github.com/godaddy/cli/compare/v0.2.23...v0.2.24) (2026-09-29)


### Bug Fixes

* **hosting:** allow hyphen-prefixed deployment IDs ([#302](https://github.com/godaddy/cli/issues/302)) ([2410e76](https://github.com/godaddy/cli/commit/2410e76a56f7a612afce60e291123ea0fa2cd1a4))

## [0.2.23](https://github.com/godaddy/cli/compare/v0.2.22...v0.2.23) (2026-09-29)


### Features

* **import:** replace init from-existing with a dedicated import command ([#266](https://github.com/godaddy/cli/issues/266)) ([7c9d4db](https://github.com/godaddy/cli/commit/7c9d4db8e72a595461f18fe02bb6afb51b71ecb3))
* **spec:** add dedicated command for full spec output ([#285](https://github.com/godaddy/cli/issues/285)) ([0551a80](https://github.com/godaddy/cli/commit/0551a802f9479abc491fa8643779d4eab59776ea))


### Bug Fixes

* **purchase:** tell AI assistants to confirm price before charging ([#299](https://github.com/godaddy/cli/issues/299)) ([7731ba2](https://github.com/godaddy/cli/commit/7731ba27df71eb1f53e6ebec432b2ef67fa15065))

## [0.2.22](https://github.com/godaddy/cli/compare/v0.2.21...v0.2.22) (2026-09-28)


### Features

* **malware:** add gddy malware scan run command ([#290](https://github.com/godaddy/cli/issues/290)) ([c0ea763](https://github.com/godaddy/cli/commit/c0ea763cccfd495ce3842a242b13aaf6774347d5))


### Bug Fixes

* **domain:** surface premium domain fees in available/suggest/quote ([#294](https://github.com/godaddy/cli/issues/294)) ([ef30da1](https://github.com/godaddy/cli/commit/ef30da1bce310b57241e6e906d691b84258603eb))

## [0.2.21](https://github.com/godaddy/cli/compare/v0.2.20...v0.2.21) (2026-09-24)


### Features

* **cli:** promote hosting, email, and shopping out of beta ([#287](https://github.com/godaddy/cli/issues/287)) ([39e4c3e](https://github.com/godaddy/cli/commit/39e4c3ec028937b0624d3d0169d7e5c1d9796129))
* **db:** add experimental `db tunnel` (MySQL over WebSocket) ([#249](https://github.com/godaddy/cli/issues/249)) ([3b16c6b](https://github.com/godaddy/cli/commit/3b16c6bf6cd7326dbb4cc7b0de450a86a160a887))
* **hosting:** add MHWP app type behind a feature flag ([#289](https://github.com/godaddy/cli/issues/289)) ([5c2597d](https://github.com/godaddy/cli/commit/5c2597d7a1c5a545df1decb1114e265b09b7fd27))
* **platform:** support OAuth redirect URIs in manifests ([#288](https://github.com/godaddy/cli/issues/288)) ([1b1b7e2](https://github.com/godaddy/cli/commit/1b1b7e23f377b4744acf6a25d7886e3fdace1ffc))
* **platform:** support settings config capability ([#284](https://github.com/godaddy/cli/issues/284)) ([c61e1bb](https://github.com/godaddy/cli/commit/c61e1bbfe2f6741830feb1ad352859d31fd19c12))


### Bug Fixes

* **email:** Email purchase as next action in eligibility check ([#281](https://github.com/godaddy/cli/issues/281)) ([4ee8b41](https://github.com/godaddy/cli/commit/4ee8b4149eacebb12386b9694d22388092646e8c))
* **shopping:** instruct AI agents to require agreement review before checkout ([#286](https://github.com/godaddy/cli/issues/286)) ([ac72a5b](https://github.com/godaddy/cli/commit/ac72a5b3b51b952079f68c7cfddaa986d0b5ed5b))


### Miscellaneous

* **hosting:** import types at top of hosting client file ([#278](https://github.com/godaddy/cli/issues/278)) ([fd8e024](https://github.com/godaddy/cli/commit/fd8e024ff0982ae6bdd180889de5faed2a910ee4))

## [0.2.20](https://github.com/godaddy/cli/compare/v0.2.19...v0.2.20) (2026-09-18)


### Bug Fixes

* **hosting:** use WEB_HOSTING as hosting-product flag in next … ([#275](https://github.com/godaddy/cli/issues/275)) ([1d9c005](https://github.com/godaddy/cli/commit/1d9c005318bbbb2b871aaf66b131bf9ef8b91adb))
* **shopping:** restore product description field and use typed Shopping client throughout ([#272](https://github.com/godaddy/cli/issues/272)) ([38a2424](https://github.com/godaddy/cli/commit/38a2424b86fb8ef3e9447045b086330af006de35))


### Code Refactoring

* **hosting:** Generate spec-driven hosting schema for catalog and create HTTP client from schema ([#276](https://github.com/godaddy/cli/issues/276)) ([5320554](https://github.com/godaddy/cli/commit/5320554f17ce97a627a45541dfc13917bfe37034))

## [0.2.19](https://github.com/godaddy/cli/compare/v0.2.18...v0.2.19) (2026-09-17)


### Miscellaneous

* **hosting:** Implement shopping hint in hosting guide when custome… ([#273](https://github.com/godaddy/cli/issues/273)) ([5b60267](https://github.com/godaddy/cli/commit/5b6026709893b6695d73bba40733e153342e2ba3))

## [0.2.18](https://github.com/godaddy/cli/compare/v0.2.17...v0.2.18) (2026-09-17)


### Features

* **repo:** generate CODEOWNERS from a reviewer config and align source layout with product ownership ([#265](https://github.com/godaddy/cli/issues/265)) ([0f85459](https://github.com/godaddy/cli/commit/0f854596158c190f8a5f67cf4bb7c8ce16f702b6))


### Bug Fixes

* **api-catalog:** refresh upstream specs, fix duplicated bulk-operations path prefix ([#268](https://github.com/godaddy/cli/issues/268)) ([29bc626](https://github.com/godaddy/cli/commit/29bc626aa382bc593859b3843b1140ae8bf1b90f))


### Documentation

* Update email guide to call shopping CL for email purchase ([#271](https://github.com/godaddy/cli/issues/271)) ([ea97ddf](https://github.com/godaddy/cli/commit/ea97ddfdf5766684dd2a2a8bbac4631e5ef048e2))

## [0.2.17](https://github.com/godaddy/cli/compare/v0.2.16...v0.2.17) (2026-09-16)


### Features

* **shopping:** add Order Management API commands ([#253](https://github.com/godaddy/cli/issues/253)) ([2611a7a](https://github.com/godaddy/cli/commit/2611a7a9aa7dc1c73134b0229848bf545b83f453))

## [0.2.16](https://github.com/godaddy/cli/compare/v0.2.15...v0.2.16) (2026-09-16)


### Bug Fixes

* **domain:** unblock domain purchase for PAT-authenticated requests ([#264](https://github.com/godaddy/cli/issues/264)) ([bea9293](https://github.com/godaddy/cli/commit/bea9293a68414e92c4f735d6549a51070786a09b))

## [0.2.15](https://github.com/godaddy/cli/compare/v0.2.14...v0.2.15) (2026-09-16)


### Features

* Add CLI command groups for Hosting API ([#248](https://github.com/godaddy/cli/issues/248)) ([0c5cea0](https://github.com/godaddy/cli/commit/0c5cea0dc58124238f6343b2ecf7efa207c4a5e6))

## [0.2.14](https://github.com/godaddy/cli/compare/v0.2.13...v0.2.14) (2026-09-15)


### Features

* **platform:** add init from-existing flag to sync app config into godaddy.toml ([#254](https://github.com/godaddy/cli/issues/254)) ([4715518](https://github.com/godaddy/cli/commit/4715518e8fd859b8ab19d9b6e45e55103aa7039f))


### Bug Fixes

* **deps:** update rustls to patch TLS 1.3 handshake advisory ([#258](https://github.com/godaddy/cli/issues/258)) ([9124112](https://github.com/godaddy/cli/commit/9124112a33cb8319e4776feaf647866d5dd07414))
* **dns:** enforce TLSA/CAA required fields for lower-case --type ([#256](https://github.com/godaddy/cli/issues/256)) ([bc308dc](https://github.com/godaddy/cli/commit/bc308dc3927ad14eeab4ca5ae8730120f4969031))

## [0.2.13](https://github.com/godaddy/cli/compare/v0.2.12...v0.2.13) (2026-09-10)


### Features

* **dns:** add HTTPS, SVCB, and TLSA record support ([#246](https://github.com/godaddy/cli/issues/246)) ([ba6eace](https://github.com/godaddy/cli/commit/ba6eace045f9944a81c4be103f3bb0a38b68b6d8))
* **platform:** add store app enablements command ([#251](https://github.com/godaddy/cli/issues/251)) ([b931877](https://github.com/godaddy/cli/commit/b931877db9f44fa93538b371da43908d5433a60a))


### Bug Fixes

* **api-catalog:** resync spec drift and support TLSA DNS records ([#244](https://github.com/godaddy/cli/issues/244)) ([fccd2fd](https://github.com/godaddy/cli/commit/fccd2fd24ff253d13475b195f826ce2aaa2db1de))
* **api-catalog:** resync spec drift and test the whole workspace in CI ([#241](https://github.com/godaddy/cli/issues/241)) ([efe8749](https://github.com/godaddy/cli/commit/efe8749a93f038435820fb63387d038a64c7770b))
* **email:** Updating to align with productivity panel api ([#245](https://github.com/godaddy/cli/issues/245)) ([d5bb34d](https://github.com/godaddy/cli/commit/d5bb34dbcb978e36acb7a3df1de05eb0564e486e))


### Documentation

* Updated the email guide ([#252](https://github.com/godaddy/cli/issues/252)) ([7139908](https://github.com/godaddy/cli/commit/7139908a7a330b2fc677f2bc845eaecb4ff0e4e2))

## [0.2.12](https://github.com/godaddy/cli/compare/v0.2.11...v0.2.12) (2026-09-01)


### Features

* **deps:** bump cli-engine to 0.9.3 ([#239](https://github.com/godaddy/cli/issues/239)) ([cfde433](https://github.com/godaddy/cli/commit/cfde433f3697fc82148394ad08cbf4745b9ad1d2))
* **platform:** add support for settings-link-v1 schema ([#234](https://github.com/godaddy/cli/issues/234)) ([c61ef7b](https://github.com/godaddy/cli/commit/c61ef7b6d281c52873346ee7610b6c8c468752e7))


### Bug Fixes

* **api-catalog:** unify spec pulling, catalog generation, and domains-client codegen ([#236](https://github.com/godaddy/cli/issues/236)) ([d7be5fd](https://github.com/godaddy/cli/commit/d7be5fd671c5e90a94ca03423c6f3e0fc8d4510b))
* **api-search:** make operationId the leading default column ([#238](https://github.com/godaddy/cli/issues/238)) ([6546339](https://github.com/godaddy/cli/commit/654633916e16f29bd1052e8a9c1dc8b96b7a3d14))

## [0.2.11](https://github.com/godaddy/cli/compare/v0.2.10...v0.2.11) (2026-08-25)


### Bug Fixes

* **email:** pointing to EFD vs productivity panel api ([#232](https://github.com/godaddy/cli/issues/232)) ([4bc57a1](https://github.com/godaddy/cli/commit/4bc57a17c3c516bc1f7c59ca6968486ef5fbd963))


### Build System

* **deps:** upgrade cli-engine to 0.9 and progenitor to 0.14 for reqwest 0.13 ([#228](https://github.com/godaddy/cli/issues/228)) ([764adc1](https://github.com/godaddy/cli/commit/764adc18a549cde05367ce03a792e57df64b9cdc))

## [0.2.10](https://github.com/godaddy/cli/compare/v0.2.9...v0.2.10) (2026-08-24)


### Features

* **email:** Added CLI support for panel based email services ([#212](https://github.com/godaddy/cli/issues/212)) ([c99004a](https://github.com/godaddy/cli/commit/c99004a571517b045d67c05540c5936d6fcc666e))


### Bug Fixes

* **extensions:** restore pre-bundle AST security scan [DEVEX-710] ([#208](https://github.com/godaddy/cli/issues/208)) ([e3a2010](https://github.com/godaddy/cli/commit/e3a2010f6040bc9c6781f52a72d1dbab7a5a1e88))
* omit null settings presentation fields ([#225](https://github.com/godaddy/cli/issues/225)) ([ef745d9](https://github.com/godaddy/cli/commit/ef745d98f5be9bb2dda423648a73b6e64048bc25))

## [0.2.9](https://github.com/godaddy/cli/compare/v0.2.8...v0.2.9) (2026-08-21)


### Features

* **app:** add settings support for app registration ([#216](https://github.com/godaddy/cli/issues/216)) ([74934c2](https://github.com/godaddy/cli/commit/74934c266d580a247b146767fd3802e0bd240eb0))
* **platform:** promote namespace to GA ([#223](https://github.com/godaddy/cli/issues/223)) ([8b9dd21](https://github.com/godaddy/cli/commit/8b9dd219b4f4dac286d865f239777f2ca1cb3983))

## [0.2.8](https://github.com/godaddy/cli/compare/v0.2.7...v0.2.8) (2026-08-19)


### Features

* **cli:** right-align numeric table columns on cli-engine 0.8.6 ([#219](https://github.com/godaddy/cli/issues/219)) ([2647579](https://github.com/godaddy/cli/commit/2647579ee113183099cf0cf243d0bcb37aa428d3))

## [0.2.7](https://github.com/godaddy/cli/compare/v0.2.6...v0.2.7) (2026-08-18)


### Features

* **domain:** support premium domains and full-term pricing in list/available ([8c2367a](https://github.com/godaddy/cli/commit/8c2367a8431df75e47532ca934cb9faae9028a2c))
* **environments:** read DevX Core URL from config (DEVX-793) ([#190](https://github.com/godaddy/cli/issues/190)) ([d772045](https://github.com/godaddy/cli/commit/d7720453d67240df97fa1b945d390f7ad2a80d0b))


### Bug Fixes

* **platform:** complete deploy stream and sync manifest metadata ([#217](https://github.com/godaddy/cli/issues/217)) ([f3dfb2e](https://github.com/godaddy/cli/commit/f3dfb2ef867b6f80ec7899a7747608fd4edebb89))
* **platform:** remove direct application status updates (DEVX-927) ([#218](https://github.com/godaddy/cli/issues/218)) ([ab07767](https://github.com/godaddy/cli/commit/ab07767c30115f13f724d7b404fb96b922e6f6ef))
* **tests:** Close Rust test-coverage gaps ([#214](https://github.com/godaddy/cli/issues/214)) ([e26912b](https://github.com/godaddy/cli/commit/e26912bb027aa68de387815646689bdf8c60e80e))


### Code Refactoring

* **environments:** split mod.rs into config/devx_core/catalog submodules ([#213](https://github.com/godaddy/cli/issues/213)) ([4bf3a00](https://github.com/godaddy/cli/commit/4bf3a009bb8cfb9cc305586a45e2e6586c49cfbc))

## [0.2.6](https://github.com/godaddy/cli/compare/v0.2.5...v0.2.6) (2026-08-17)


### Features

* **actions-catalog:** add context-safe truncation for list/describe output ([#182](https://github.com/godaddy/cli/issues/182)) ([91cc165](https://github.com/godaddy/cli/commit/91cc165e6729548eb5ef7adfb16ec67a55575d98))
* **api-explorer:** support `api call` by operation id with parameter substitution ([#209](https://github.com/godaddy/cli/issues/209)) ([cd8890a](https://github.com/godaddy/cli/commit/cd8890a91b2a22e2f48c47d53568b20f684bc22d))
* Improve guides ([#210](https://github.com/godaddy/cli/issues/210)) ([3832ff0](https://github.com/godaddy/cli/commit/3832ff0e93ce881a7979d8c4cc59322c329a1512))

## [0.2.5](https://github.com/godaddy/cli/compare/v0.2.4...v0.2.5) (2026-08-12)


### Features

* **api-explorer:** add `api graphql` command group for GraphQL-backed domains ([#200](https://github.com/godaddy/cli/issues/200)) ([c35ecd8](https://github.com/godaddy/cli/commit/c35ecd8a6348b0b6dacb543ed4f8746e36757a82))


### Bug Fixes

* **api-catalog:** parse federated GraphQL schemas and stabilize manifest order ([#204](https://github.com/godaddy/cli/issues/204)) ([118f3f2](https://github.com/godaddy/cli/commit/118f3f2bc44cdc3022b5f85c93c747a81eef6131))
* **platform:** list apps across all App Registry statuses ([#206](https://github.com/godaddy/cli/issues/206)) ([737e91b](https://github.com/godaddy/cli/commit/737e91b60a1375385d11cb772d521ba3e4175c8d))


### Documentation

* Improve new user experience ([#202](https://github.com/godaddy/cli/issues/202)) ([90fb564](https://github.com/godaddy/cli/commit/90fb564e4d04b307b78866b44605e0b7ea394f15))


### Miscellaneous

* **scanner:** Review Scan blocking rules ([acc3c9c](https://github.com/godaddy/cli/commit/acc3c9caeb4742eb518400c6cfff6291067cbe04))
* **scanner:** Review Scan blocking rules ([#191](https://github.com/godaddy/cli/issues/191)) ([acc3c9c](https://github.com/godaddy/cli/commit/acc3c9caeb4742eb518400c6cfff6291067cbe04))

## [0.2.4](https://github.com/godaddy/cli/compare/v0.2.3...v0.2.4) (2026-08-11)


### Features

* **domain:** show registration period with its unit in the default table ([#199](https://github.com/godaddy/cli/issues/199)) ([4de0e3e](https://github.com/godaddy/cli/commit/4de0e3e32716ea5b75603b1784d7578ab9cb0aa9))
* **update:** nudge shell-completion refresh after a real update ([#197](https://github.com/godaddy/cli/issues/197)) ([7b49a46](https://github.com/godaddy/cli/commit/7b49a4601e6d8385340db2c6678480b0c88c2675))


### Bug Fixes

* **cli:** render platform actions list as a table with pagination ([#198](https://github.com/godaddy/cli/issues/198)) ([3c7deca](https://github.com/godaddy/cli/commit/3c7deca563946ffa3563e56fbd93895ca079574f))
* **release:** update version argument support ([#195](https://github.com/godaddy/cli/issues/195)) ([2964db2](https://github.com/godaddy/cli/commit/2964db2fd567e5d389270f323b62c5afb810d0fe))


### Miscellaneous

* **rust:** enforce command-tree file structure; split oversized modules ([#192](https://github.com/godaddy/cli/issues/192)) ([0b5b131](https://github.com/godaddy/cli/commit/0b5b1312c65c8e9607754b8672ee1b3f6d60c594))

## [0.2.3](https://github.com/godaddy/cli/compare/v0.2.2...v0.2.3) (2026-08-10)


### Features

* **cli:** opt into cli-engine's pagination for domain/dns list and api search [DEVEX-972] ([#189](https://github.com/godaddy/cli/issues/189)) ([8482450](https://github.com/godaddy/cli/commit/8482450805073acc1050ca800ca7f6ba0f2ae3a4))

## [0.2.2](https://github.com/godaddy/cli/compare/v0.2.1...v0.2.2) (2026-08-06)


### Features

* **api-explorer:** add command hyperlinks for large output [DEVEX-967] ([#187](https://github.com/godaddy/cli/issues/187)) ([bfcc4be](https://github.com/godaddy/cli/commit/bfcc4be60083c11b0c797ff95024bf489170766c))
* **cli:** convert command args to cli-engine's typed-args API ([#181](https://github.com/godaddy/cli/issues/181)) ([b6bf793](https://github.com/godaddy/cli/commit/b6bf79300d04df023503628e1dd7c0785cd515c9))
* **output:** render nested arrays/objects as tables instead of raw JSON [DEVEX-968] ([#180](https://github.com/godaddy/cli/issues/180)) ([9c15fd2](https://github.com/godaddy/cli/commit/9c15fd295a51cbff52d6838dff624147a6f1f172))


### Bug Fixes

* **auth:** report per-environment status and refresh-token availability ([#184](https://github.com/godaddy/cli/issues/184)) ([cf7d9f5](https://github.com/godaddy/cli/commit/cf7d9f554c9812f19cab14576d46f081cbfbba50))
* **env:** add app config summary to env info [DEVEX-715] ([#185](https://github.com/godaddy/cli/issues/185)) ([9f85943](https://github.com/godaddy/cli/commit/9f85943e3f97165bc62d378b9e3ff720de390002))
* **extensions:** Rust bundler/deploy path parity with TS [DEVEX-712] ([#177](https://github.com/godaddy/cli/issues/177)) ([e995f99](https://github.com/godaddy/cli/commit/e995f990f00d5d1e4ec9afc44ac1631691d0a977))
* Node.js Hosting CLI deployments --limit flag typing issue ([#183](https://github.com/godaddy/cli/issues/183)) ([4028ff1](https://github.com/godaddy/cli/commit/4028ff1f612ddbf52d894e9c0ee0096af429ab7f))


### Miscellaneous

* **nodejs:** update --help descriptions for Node.js Hosting CLI com… ([#186](https://github.com/godaddy/cli/issues/186)) ([71ae7a5](https://github.com/godaddy/cli/commit/71ae7a5a55a863544a24725a927d45ac01ed8893))

## [0.2.1](https://github.com/godaddy/cli/compare/v0.2.0...v0.2.1) (2026-08-01)


### Bug Fixes

* **cli:** drop experimental platform suggestion, fix stale --search doc ([#174](https://github.com/godaddy/cli/issues/174)) ([48047d1](https://github.com/godaddy/cli/commit/48047d11c398833da755d35e5d6e7fcb799fa908))

## [0.2.0](https://github.com/godaddy/cli/compare/v0.1.16...v0.2.0) (2026-08-01)


### ⚠ BREAKING CHANGES

* **env:** `--search` is now a real `search <query...> [--scope <path>]` command (from cli-engine 0.5.0), not a global flag that could attach to (and silently swallow the output of) any other command. Per-environment override env vars are now app-scoped (`GDDY_AUTH_URL`, `GDDY_TOKEN_URL`, `GDDY_DOMAINS_API_URL`, `GDDY_ACCOUNT_URL`) instead of environment-scoped (`<ENV>_OAUTH_AUTH_URL`, `<ENV>_OAUTH_TOKEN_URL`, `<ENV>_DOMAINS_API_URL`, `<ENV>_ACCOUNT_URL`); `api_url` is no longer env-var overridable at all. An environment defined only via `<PREFIX>_API_URL`, with no compiled-in or `environments.toml` entry, no longer resolves — every environment must now be a builtin (`ote`/`prod`) or a real `environments.toml` entry. A malformed (non-blank) override, from an env var or `environments.toml`, is now a hard error instead of silently falling back to the derived default (blank/ whitespace-only overrides still fall back, unchanged). An unknown or misconfigured `--env` is now a hard error everywhere, instead of silently falling back to prod's API URL.

### Features

* **api:** restore agent-safe describe/list/search output [DEVEX-702] ([#169](https://github.com/godaddy/cli/issues/169)) ([1f33ec6](https://github.com/godaddy/cli/commit/1f33ec604cd9837fcd1d8ab4f16f8d3d19204135))
* **env:** migrate gddy onto cli-engine's declarative EnvConfig (DEVEX-947) ([#171](https://github.com/godaddy/cli/issues/171)) ([44f7368](https://github.com/godaddy/cli/commit/44f73684d92548c054b44c45dc8028c79215ff25))
* **webhook:** Normalize webhook output and truncate larger results ([#165](https://github.com/godaddy/cli/issues/165)) ([af59d11](https://github.com/godaddy/cli/commit/af59d11afc04bed03c64ef2dbdf80678a115ca4e))


### Bug Fixes

* Mapped response to { eventType, description } per event, added 50-item truncation with temp file fallback, and returned { events, total, shown, truncated, full_output } matching the original TS behavior ([af59d11](https://github.com/godaddy/cli/commit/af59d11afc04bed03c64ef2dbdf80678a115ca4e))


### Miscellaneous

* **cicd:** Add audit step and regenerate lock file ([#158](https://github.com/godaddy/cli/issues/158)) ([4ed50e8](https://github.com/godaddy/cli/commit/4ed50e8ba0c747744bccbdb78ca0f903759345cf))

## [0.1.16](https://github.com/godaddy/cli/compare/v0.1.15...v0.1.16) (2026-07-30)


### Features

* **errors:** map failures to stable codes and top-level fix [DEVEX-945] ([#162](https://github.com/godaddy/cli/issues/162)) ([576641c](https://github.com/godaddy/cli/commit/576641c9416cd2ec2cf85cb1d39d1bfd32ffb93f))


### Bug Fixes

* **api-catalog:** distinguish $defs keys for same-file property refs [DEVEX-965] ([#168](https://github.com/godaddy/cli/issues/168)) ([80d3abe](https://github.com/godaddy/cli/commit/80d3abebd25192df226f068f2e0fa6854df6ebd4))
* **api-catalog:** resync drift, normalize domains base URL, sort + env-aware routing ([#167](https://github.com/godaddy/cli/issues/167)) ([339db2d](https://github.com/godaddy/cli/commit/339db2dab8bea36d8e411dcc5699f184295e857a))
* **config:** restore godaddy.toml schema validation [DEVEX-714] ([#166](https://github.com/godaddy/cli/issues/166)) ([4cfa3e4](https://github.com/godaddy/cli/commit/4cfa3e4afd22684116e117f4313f58970514115c))

## [0.1.15](https://github.com/godaddy/cli/compare/v0.1.14...v0.1.15) (2026-07-28)


### Features

* **application init:** gate creation on onboarding (DEVX-545) ([#139](https://github.com/godaddy/cli/issues/139)) ([afa87e2](https://github.com/godaddy/cli/commit/afa87e235ad995d65907dbc8ac9673c708e621fd))
* **paas:** add GitHub operations for Node.js Hosting CLI command group ([#135](https://github.com/godaddy/cli/issues/135)) ([1de4b88](https://github.com/godaddy/cli/commit/1de4b881e281626a3b3dd764d1452efbf7f5e9d7))
* **platform:** namespace Developer Platform commands (DEVX-621) ([#149](https://github.com/godaddy/cli/issues/149)) ([faf89cc](https://github.com/godaddy/cli/commit/faf89cc8ee0ccbd82bfefda9535a569ee629ace0))


### Bug Fixes

* **onboarding:** send CLI User-Agent header ([#157](https://github.com/godaddy/cli/issues/157)) ([467c7f7](https://github.com/godaddy/cli/commit/467c7f74bd35948fddbfa6c02529ba6f85d4cbed))


### Code Refactoring

* improve agent UX for Node.js Hosting CLI commands ([#153](https://github.com/godaddy/cli/issues/153)) ([ff56ec6](https://github.com/godaddy/cli/commit/ff56ec6c90dbd9242d366202eafaa887794faa77))


### Tests

* **api:** cover commerce scope step-up inputs ([#150](https://github.com/godaddy/cli/issues/150)) ([403dc71](https://github.com/godaddy/cli/commit/403dc71674d1edb939c8dcf624ebbe352dc38ed8))

## [0.1.14](https://github.com/godaddy/cli/compare/v0.1.13...v0.1.14) (2026-07-23)


### Features

* **env:** consolidate onto cli-engine's shared Environments, wire feature-flag stages (DEVEX-929) ([#145](https://github.com/godaddy/cli/issues/145)) ([a6f48fe](https://github.com/godaddy/cli/commit/a6f48fe3dbbe4996e0ba6b540cc284637ffd698a))

## [0.1.13](https://github.com/godaddy/cli/compare/v0.1.12...v0.1.13) (2026-07-22)


### Features

* **dns:** add --replace-conflicting-types flag, fix CNAME conflict errors ([#102](https://github.com/godaddy/cli/issues/102)) ([2c0e576](https://github.com/godaddy/cli/commit/2c0e576048e393af8d35c78ed2bee6cbfa78af4f))
* **dry-run:** let dry-run validate input and preview real effects ([#141](https://github.com/godaddy/cli/issues/141)) ([6651c6b](https://github.com/godaddy/cli/commit/6651c6be293aa93fc48503a7486353d23d2aadc1))


### Bug Fixes

* **application validate:** restore remote application state checks ([#134](https://github.com/godaddy/cli/issues/134)) [DEVEX-708] ([b84ddb0](https://github.com/godaddy/cli/commit/b84ddb05c42c1b66e571818e3759f20e108347a0))
* **dns:** stop `dns set` from wiping zones via the v3 replace-record PUT ([#143](https://github.com/godaddy/cli/issues/143)) ([90c2408](https://github.com/godaddy/cli/commit/90c240831e20104a7dcc326fc3b7b0a57469af0e))

## [0.1.12](https://github.com/godaddy/cli/compare/v0.1.11...v0.1.12) (2026-07-20)


### Bug Fixes

* **pat:** stop over-specifying PAT shape in error and docs (DEVEX-889) ([#131](https://github.com/godaddy/cli/issues/131)) ([92144a3](https://github.com/godaddy/cli/commit/92144a3f3a1ac041b86ac26eb1a7eb06999d503d))

## [0.1.11](https://github.com/godaddy/cli/compare/v0.1.10...v0.1.11) (2026-07-20)


### Bug Fixes

* **api-explorer:** remove broken --query flag, add domains catalog source (DEVEX-898) ([#124](https://github.com/godaddy/cli/issues/124)) ([c07994a](https://github.com/godaddy/cli/commit/c07994a9fa7c141b10db610cca20eea383b7565e))
* **application update:** restore --status `ACTIVE | INACTIVE` ([#132](https://github.com/godaddy/cli/issues/132)) [DEVEX-709] ([565e0d7](https://github.com/godaddy/cli/commit/565e0d75d956d18823338605eac0198964167128))
* **extensions:** restore UI extension targets on add + deploy (DEVX-541) ([#107](https://github.com/godaddy/cli/issues/107)) ([247f712](https://github.com/godaddy/cli/commit/247f71254c1916b0126384e81af325863be84957))

## [0.1.10](https://github.com/godaddy/cli/compare/v0.1.9...v0.1.10) (2026-07-17)


### Bug Fixes

* **application init:** align with TS config seeding and validation ([#126](https://github.com/godaddy/cli/issues/126)) (DEVEX-707) ([1cfcda2](https://github.com/godaddy/cli/commit/1cfcda210edb305615a92ae433e11833392bcd85))
* **domain:** validate domain and nameserver hostname shape before the API call ([#127](https://github.com/godaddy/cli/issues/127)) ([9348495](https://github.com/godaddy/cli/commit/934849587684cc4f221b94bae1f162c95aa69a66))

## [0.1.9](https://github.com/godaddy/cli/compare/v0.1.8...v0.1.9) (2026-07-17)


### Bug Fixes

* **application deploy:** guarantee a terminal result/error NDJSON event (DEVX-544) ([#114](https://github.com/godaddy/cli/issues/114)) ([1d0fb2d](https://github.com/godaddy/cli/commit/1d0fb2d3d04b9ef5201d0322b2104e6e638f4573))
* **domain:** show renewal price consistently across available/quote/suggest (GDDEVPLAT-133) ([#125](https://github.com/godaddy/cli/issues/125)) ([71e4eea](https://github.com/godaddy/cli/commit/71e4eea5da9a6d8a547560e40b211229f9213166))

## [0.1.8](https://github.com/godaddy/cli/compare/v0.1.7...v0.1.8) (2026-07-17)


### Bug Fixes

* **domain suggest:** validate --limit against the v3 API's 50-suggestion cap (DEVEX-883) ([#117](https://github.com/godaddy/cli/issues/117)) ([c409719](https://github.com/godaddy/cli/commit/c409719be3344ede4eb3ffe1e487c13e4f023f1a))

## [0.1.7](https://github.com/godaddy/cli/compare/v0.1.6...v0.1.7) (2026-07-17)


### Features

* **auth:** add live OAuth scope registry via `gddy auth scopes` (DEVEX-886, DEVEX-891) ([#116](https://github.com/godaddy/cli/issues/116)) ([cb16cc9](https://github.com/godaddy/cli/commit/cb16cc9dfa1fcc717e71b70a5c94e41e0c787bcf))

## [0.1.6](https://github.com/godaddy/cli/compare/v0.1.5...v0.1.6) (2026-07-16)


### Bug Fixes

* **payment-methods:** rename gddy payments to gddy payment-methods (DEVEX-900) ([#119](https://github.com/godaddy/cli/issues/119)) ([67512bc](https://github.com/godaddy/cli/commit/67512bc39b91a4a45e360ac127b7165c82124439))

## [0.1.5](https://github.com/godaddy/cli/compare/v0.1.4...v0.1.5) (2026-07-16)


### Bug Fixes

* **auth:** validate requested OAuth scopes against the CLI's registry (DEVEX-894) ([#108](https://github.com/godaddy/cli/issues/108)) ([6abd2ee](https://github.com/godaddy/cli/commit/6abd2ee7b52be482f68a137a8527dc469da261a0))

## [0.1.4](https://github.com/godaddy/cli/compare/v0.1.3...v0.1.4) (2026-07-15)


### Features

* **api-catalog:** add drift guards for the embedded catalog (DEVX-549) ([#98](https://github.com/godaddy/cli/issues/98)) ([3605d8e](https://github.com/godaddy/cli/commit/3605d8e96a8c4c895da1821e1258c8f01bec8254))


### Bug Fixes

* **api-call:** apply headers, error on non-2xx, GraphQL errors, output shape (DEVX-546) ([#97](https://github.com/godaddy/cli/issues/97)) ([29529c6](https://github.com/godaddy/cli/commit/29529c61dcdcbced7a6214616f19b31153acc2c5))
* **api-catalog:** resolve discriminator.mapping refs to #/$defs pointers (DEVX-548) ([#96](https://github.com/godaddy/cli/issues/96)) ([0b9d565](https://github.com/godaddy/cli/commit/0b9d56542b84e3e93bb0497f5c99291e6237f0eb))
* **application deploy:** activate release and promote app to ACTIVE (DEVEX-704) ([#103](https://github.com/godaddy/cli/issues/103)) ([87457ef](https://github.com/godaddy/cli/commit/87457ef6545a51db005205972f2436068604284d))
* **domain:** comma-join repeatable TLD flags before sending as query params (DEVEX-882) ([#106](https://github.com/godaddy/cli/issues/106)) ([ada4a93](https://github.com/godaddy/cli/commit/ada4a93700f9a9d80e5bf8b8b1adb3dcc8aa6ac3))
* **release:** include actions, subscriptions, UI extensions in release (DEVX-540) ([#100](https://github.com/godaddy/cli/issues/100)) ([afd8d9b](https://github.com/godaddy/cli/commit/afd8d9beda13a130bc959cdbfc1925b251ec9e1b))

## [0.1.3](https://github.com/godaddy/cli/compare/v0.1.2...v0.1.3) (2026-07-11)


### Features

* **domain list:** hide cancelled/non-visible domains by default ([#94](https://github.com/godaddy/cli/issues/94)) ([ad17cd3](https://github.com/godaddy/cli/commit/ad17cd33f1f0c54723b97ee718a5fc48b856211a))

## [0.1.2](https://github.com/godaddy/cli/compare/v0.1.1...v0.1.2) (2026-07-10)


### Features

* flatten domain suggest term pricing and prefix next-actions with gddy ([#90](https://github.com/godaddy/cli/issues/90)) ([6f7a7a9](https://github.com/godaddy/cli/commit/6f7a7a9f2a13536a901f827c21e9804386f18812))


### Bug Fixes

* use non-API GitHub redirect for update checks, add --force to update apply ([#91](https://github.com/godaddy/cli/issues/91)) ([60cc92d](https://github.com/godaddy/cli/commit/60cc92d7a325b7d65350b2599e494b716bc1d222))

## [0.1.1](https://github.com/godaddy/cli/compare/v0.1.0...v0.1.1) (2026-07-09)


### Features

* add `domain operation status` to poll async domain operations ([#86](https://github.com/godaddy/cli/issues/86)) ([4ad277c](https://github.com/godaddy/cli/commit/4ad277c0b64cc2bae4707943c03b23adae195fe2))
* add gddy payments add command ([f28deb2](https://github.com/godaddy/cli/commit/f28deb21ec089a7ef19e6b0a0c2d33ebb5ea866a))
* add gddy payments add command ([42e3be6](https://github.com/godaddy/cli/commit/42e3be6e86465e8c1d0948c9f5808ed799bc099c))
* add more next-actions across commands ([#83](https://github.com/godaddy/cli/issues/83)) ([a62460b](https://github.com/godaddy/cli/commit/a62460bf3091a7db695da63848295eb9b8b1ad1c))
* add Personal Access Token (PAT) support ([#80](https://github.com/godaddy/cli/issues/80)) ([827d448](https://github.com/godaddy/cli/commit/827d4485b2e7c1f90d2b546962c0d32d21d0bfe3))
* default to prod, fix cross-platform config writes, support Windows installs ([#54](https://github.com/godaddy/cli/issues/54)) ([43ad0ad](https://github.com/godaddy/cli/commit/43ad0ade523d26ff61851047ff5fc9128c441bf0))
* DEV/TEST environments + OAuth scope step-up (DEVEX-719) ([#57](https://github.com/godaddy/cli/issues/57)) ([32cd77e](https://github.com/godaddy/cli/commit/32cd77e3ed66e3e0f183f9b8e627c2e18fb090be))
* DNS record management + domain list, with output-field discovery ([#65](https://github.com/godaddy/cli/issues/65)) ([fa66cfa](https://github.com/godaddy/cli/commit/fa66cfa34b20eff2687f1f6e84510bcc6c1dfa51))
* domain availability + suggest via spec-generated client ([#59](https://github.com/godaddy/cli/issues/59)) ([f56cd21](https://github.com/godaddy/cli/commit/f56cd21b47856ce2792a2000a6209cfc6ed7e549))
* domain purchase (v2 register) + domain get ([#70](https://github.com/godaddy/cli/issues/70)) ([96696ca](https://github.com/godaddy/cli/commit/96696ca8c99d506261f727954540dd28c414649f))
* integrate Node.js Hosting public API with new CLI ([#78](https://github.com/godaddy/cli/issues/78)) ([8877abe](https://github.com/godaddy/cli/commit/8877abe53be39da35e3e4c8a91390097530eb5a0))
* migrate domain & dns commands to the v3 Domains API ([#76](https://github.com/godaddy/cli/issues/76)) ([c39fbeb](https://github.com/godaddy/cli/commit/c39fbebdacd51033e9cf6e0b94c75c9b95be74c3))
* publish gddy alpha binary on rust-port pushes; rename binary to gddy ([#53](https://github.com/godaddy/cli/issues/53)) ([9a37bde](https://github.com/godaddy/cli/commit/9a37bdeaebea61f87a6c08c4909fefbabcd9e180))
* **release:** release-please, self-update, no-sudo installs ([#88](https://github.com/godaddy/cli/issues/88)) ([e66f990](https://github.com/godaddy/cli/commit/e66f990f4fb504df743559058ade23d4d210e32f))
* reorganize module categories and set feature-flag stages ([#87](https://github.com/godaddy/cli/issues/87)) ([7ddf2c4](https://github.com/godaddy/cli/commit/7ddf2c41f196be6a901728ca61394e61593d44ea))


### Bug Fixes

* address PR review — account_url in environments module, URL on browser failure ([e5966ed](https://github.com/godaddy/cli/commit/e5966ed70dfe4c04902be83647f4a464ef60d305))
* adopt cli-engine 0.2.0 fail-closed auth; mark local commands no_auth ([#56](https://github.com/godaddy/cli/issues/56)) ([1cc8d98](https://github.com/godaddy/cli/commit/1cc8d9878e821455c900f33d50b174953621c5b7))
* domain-purchase data formatting + comprehensive CLI help ([#75](https://github.com/godaddy/cli/issues/75)) ([5d15d6d](https://github.com/godaddy/cli/commit/5d15d6d4b499c34c68ba21854ba719af293355ee))
* payments add always returns URL, treats browser failure as non-fatal ([#72](https://github.com/godaddy/cli/issues/72)) ([07cba90](https://github.com/godaddy/cli/commit/07cba903693f322e22b9f1fc228ebc5f0ae5a404))
* request offline_access scope for refresh tokens, centralize hosting scopes ([#85](https://github.com/godaddy/cli/issues/85)) ([b6d49c7](https://github.com/godaddy/cli/commit/b6d49c7c7e0a29e8c3b9808332efe597008367ca))
* route all HTTP clients through --debug transport logger ([#81](https://github.com/godaddy/cli/issues/81)) ([d0c94a3](https://github.com/godaddy/cli/commit/d0c94a305b1792073d3a7760ce4a6ac3616ddc11))
* stop truncating agreement URLs in `domain agreements` human output ([#82](https://github.com/godaddy/cli/issues/82)) ([6cf9112](https://github.com/godaddy/cli/commit/6cf911265f063ce164aab92e16e619fb9f379ca5))
* surface failure detail on domain purchase, unify cli-engine version ([#84](https://github.com/godaddy/cli/issues/84)) ([d3a9cd1](https://github.com/godaddy/cli/commit/d3a9cd1930167f2f947987c292ed280205fae82d))


### Miscellaneous

* bump cli-engine to 0.3.4 for non-interactive scope step-up ([#73](https://github.com/godaddy/cli/issues/73)) ([206c2b3](https://github.com/godaddy/cli/commit/206c2b3277478e69d46019681e0bb53e38578943))
