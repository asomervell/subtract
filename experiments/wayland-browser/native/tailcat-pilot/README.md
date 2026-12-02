# Subtract team pilot for Mac

Open the app and copy its device code. Send the code to the person who manages
the team pilot. They create a fresh workspace and give you an activation to
paste into the app. The app stores your device key and activation in Keychain.
On a later launch it reconnects to the same workspace. Quit with
Option–Command–Q. To enter a different activation, hold Option while opening
the app again.

## Build the pilot app

Build the [native Subtract Workspace app](../../README.md#run-the-native-mac-client)
first. The pilot bundle targets Apple silicon and uses Swift, Go, and
Tailcat v0.8.0. Build and zip the pilot from the repository root.

```sh
experiments/wayland-browser/native/tailcat-pilot/build-app.sh \
  'experiments/wayland-browser/native/target/Subtract Workspace.app' \
  '/tmp/Subtract Team Pilot.app'
ditto -c -k --keepParent '/tmp/Subtract Team Pilot.app' /tmp/Subtract-Team-Pilot.zip
```

The zip is ad-hoc signed for private pilot installation. The launcher and the
native renderer share one app and Dock icon, with a headless Tailcat process.
The Mac generates its device key at first
launch. The forwarder checks the activation against that key, binds a free
local loopback port, and terminates when the native app quits.

Provision workspaces and issue activations using the
[EC2 team pilot runbook](../../deploy/aws-pilot/README.md#enroll-a-teammate).
