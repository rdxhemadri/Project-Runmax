## What this changes

<!-- One or two sentences. What does a user notice? -->

## Why

<!-- The problem, with a link to the issue when there is one. -->

## Kind of change

- [ ] Rust engine (`core/runmax-engine`)
- [ ] JNI bridge (`core/runmax-jni`)
- [ ] Android shell (`app/`)
- [ ] Docs, CI or tests only

## Checks

- [ ] `cd core && cargo test`
- [ ] `./gradlew testDebugUnitTest`
- [ ] `./gradlew assembleDebug`
- [ ] Not run (say why)

## Tests

<!-- Which test covers the new behaviour? A new test, or an existing one that
     now passes. Say if the change is UI and you did not see it on a screen. -->

## Copying rule

- [ ] This change contains no Strava code, assets, data or trademarks, and the
      numbers come from a published source named in the change or in `docs/`.
