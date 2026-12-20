# End-to-end encryption

Phoenix Connect encrypts DMs, group DMs, and their calls on the user's device. The server stores and relays ciphertext only, so nobody who runs the server (including the Owner and staff) can read these messages.

## Device keys

Each browser makes its own device keys the first time it signs in:

- an **ECDH P-256** key for receiving message keys, and
- an **ECDSA P-256** key for signing what it sends.

The private keys are created as non-extractable WebCrypto keys and kept in IndexedDB (`phoenix-e2ee`). They never leave the device. Public keys are uploaded to `POST /users/@me/devices` (at most 20 devices per account). Removing a device (`DELETE /users/@me/devices/{id}`) stops it from receiving keys for new messages.

A DM or group DM is encrypted when every member has at least one device key. New DMs turn this on automatically. Members can change it, and the disappearing timer, with `PATCH /channels/{id}/privacy`; each change posts a small notice into the chat.

## Messages

For each message the sender:

1. makes a random AES-256-GCM key and encrypts the content (text, and the keys of any encrypted files),
2. wraps that key for every device of every member (including the sender's other devices) using an ephemeral ECDH key and HKDF-SHA256 with info `phoenix-e2ee-v1|<device id>`,
3. signs `phoenix-e2ee-v1|channel|sender device|epk|iv|ct|sorted wrapped keys` with its ECDSA key.

The envelope `{v, sender_device, iv, ct, epk, keys, sig}` is sent in the `e2ee` field of the message, and `content` is empty. The server checks only the shape of the envelope and that the sender device belongs to the sender. Files are encrypted with their own AES-GCM key and uploaded as `encrypted.bin`.

## Calls

When a call starts in an encrypted chat, one member makes a random call key and sends it to the others, wrapped like a message, through `POST /channels/{id}/e2ee/signal` (gateway event `E2EE_SIGNAL`). LiveKit's insertable-streams E2EE then encrypts audio, video, and screen share frames with that key. Live captions are off in encrypted calls, because the server cannot hear them.

## Verifying people

Each pair of people has a 60-digit **safety number** built from both users' device keys (iterated SHA-512). Compare it in person or over another channel and mark the person as verified. If their keys change later, Phoenix shows that the verification needs to be done again. Signing in on a new device shows a notice to your other devices.

## Disappearing messages

A chat can delete messages 5 minutes, 1 hour, 8 hours, 1 day, 1 week, or 30 days after they are sent. The server sets `expires_at` on each message and deletes expired ones every 15 seconds. This works in encrypted and normal chats.

## Limits

- A new device cannot read messages sent before it was added.
- Server-side features that need the text do not work on encrypted messages: AutoMod, link previews, server search, forwarding, and hash matching of uploaded files.
- Polls and voice messages are off in encrypted chats for now.
- Reporting an encrypted message sends only what the reporter chooses to share from their decrypted copy.
- This scheme does not give forward secrecy per message. Moving to MLS (OpenMLS) is planned.
