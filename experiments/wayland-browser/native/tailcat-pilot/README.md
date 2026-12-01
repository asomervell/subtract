# Subtract Cloud Pilot for Mac

Open **Subtract Cloud Pilot**, paste your workspace key, and choose **Connect**.
The app remembers the key in Keychain and opens the same workspace on the next
launch. Quit with Option–Command–Q. To enter a different key, hold Option while
opening the app again.

## Build the pilot app

Build the [native Subtract Workspace app](../../README.md#run-the-native-mac-client)
first. The pilot bundle targets Apple silicon and uses Swift, Go, and
Tailcat v0.8.0. Build and zip the pilot from the repository root.

```sh
experiments/wayland-browser/native/tailcat-pilot/build-app.sh \
  'experiments/wayland-browser/native/target/Subtract Workspace.app' \
  '/tmp/Subtract Cloud Pilot.app'
ditto -c -k --keepParent '/tmp/Subtract Cloud Pilot.app' /tmp/Subtract-Cloud-Pilot.zip
```

The zip is ad-hoc signed for private pilot installation. It contains both the
Tailcat forwarder and the native app. The forwarder binds a free local loopback
port and terminates when the native app quits.

## Issue a workspace key

Provision a separate workspace and volume for each recipient. Give each Tailcat
server its own identity and allowlist the public key from `tailcat genkey
--client`. Expose only the workspace service as Tailcat port `8080` and ensure
its `/healthz` responds with HTTP 204. Use the address file emitted by the
running Tailcat server and the corresponding client key file.

```sh
experiments/wayland-browser/native/tailcat-pilot/create-invite.py \
  "$address_file" "$client_private_key_file" "$recipient_invite_file"
```

The resulting file contains the recipient's workspace credential. Send it
privately and revoke its client key on the server if the credential needs to
be retired. The recipient can paste it into the app or import it from a local
private file through standard input.

```sh
'./Subtract Cloud Pilot.app/Contents/MacOS/subtract-cloud' --invite-from-stdin \
  < "$recipient_invite_file"
```
