# Voice

Reviewing is mostly reading, and what you write is short: a comment, a question for the assistant,
an answer. Speaking those is faster than typing them and keeps your eyes on the code. Voice input is
built in and works without setup.

In the first version, voice means dictation: speech in, text out. Reading answers aloud is a
possible later addition.

## Where you can speak

Anywhere you can type.

| Place | What speaking does |
| --- | --- |
| A comment blurb | Dictates a comment on the line or selection |
| A question blurb, or the assistant chat | Asks the assistant. With the hold-to-talk key, releasing the key sends the message. |
| The code, with no field open | Asks the assistant about the code under the pointer. Holding the key opens a question blurb there, and releasing sends it. |
| A question's answer box | Dictates the answer |
| Review-level notes and the note on a response | Dictates the note |

Voice and the assistant together mean exploring without typing: point at a name, hold the key, say
"show me where this is used", release, and the location list appears.

## How it behaves

- **Hold to talk, or tap to toggle.** Holding the voice key records while it is held. A quick tap
  starts recording and a second tap stops it. The default picks between the two by how long the key
  is held, so there is nothing to choose.
- **Text appears as you speak.** Partial results stream into the field.
- **Silence is trimmed**, so pauses do not produce stray text.
- **A clean-up pass** removes filler words and fixes punctuation. By default it is a set of local
  rules and nothing leaves the machine. A model-based pass, which does better and can follow your
  own instructions, is available when an assistant provider is configured. It sends the dictated
  text to that provider, so it is off until you turn it on.
- **It knows the code on screen.** The names visible in the viewer (the file's symbols, the
  selection, the current item) are given to the recogniser or the clean-up pass as vocabulary. So
  "session store load" can come out as `SessionStore::load`. This is the main thing a review tool
  can do for dictation that a general one cannot.
- **Nothing is posted by voice alone.** Dictation fills a field. You post the comment or send the
  message, except in the hold-to-talk case for questions to the assistant, where release-to-send
  is the point. A comment is never posted by releasing a key.

## Providers

Speech recognition sits behind one interface: audio goes in, text comes out, with partial results if
the provider has them. Which implementation is used by default depends on the platform, and you
never have to choose.

| Provider | Where it applies | Notes |
| --- | --- | --- |
| The operating system's on-device recognition | Platforms that have a good one | No download and nothing leaves the machine. Reaching it needs a native process with microphone permission. |
| A local model run by the daemon | Everywhere, and the default where the OS has none | Downloaded once, on first use, with a progress indicator. Private. Speed depends on the machine. |
| A cloud transcription API | When a provider key is available | Usually the most accurate. Audio leaves the machine, so it is never chosen silently. |
| The browser's built-in recognition | Browsers that have it | Zero setup. Some browsers offer an on-device mode, which keeps audio local; others send it to a server. Availability varies. |

**Default.** The daemon picks the best provider that works on this machine without sending audio
anywhere: the operating system's where it is good, otherwise the local model. A cloud provider is
used only if it is selected, by you or by an agent you asked. The choice per platform is settled by measurement (see
[decisions.md](decisions.md#d11-voice-providers)).

**Configurable.** The provider, the model, the microphone, the language (automatic by default),
whether to translate to English, silence trimming, the clean-up pass and its instructions, the key
and its mode, and a list of words to always spell a certain way.

## How audio flows

```mermaid
sequenceDiagram
    participant H as You
    participant U as Review UI
    participant D as Daemon
    participant S as Speech provider

    H->>U: holds the voice key, speaks
    U->>D: audio stream + names on screen
    D->>S: audio, vocabulary hints
    S-->>D: partial text
    D-->>U: partial text
    U-->>H: text appears in the field
    H->>U: releases the key
    D->>S: end of audio
    S-->>D: final text
    D->>D: clean-up pass
    D-->>U: final text
```

The UI captures the microphone and streams audio to the daemon, and the daemon talks to the
provider. This keeps provider keys and models in one place, and it works the same in a browser tab
and in a packaged shell. A browser only allows microphone capture on a secure origin; the loopback
address counts as one, and access from another machine needs HTTPS.

## Privacy

- Recording happens only while the key is held or the toggle is on, and the UI shows it.
- With an on-device or local provider, audio never leaves the machine.
- Audio is not stored. Only the resulting text is kept, where you put it.
- The dictated text stays on the machine too, unless you have turned on the model-based clean-up
  pass.
- Two things leave the machine when the provider concerned is a hosted one. The names on screen
  that are sent as vocabulary hints go to the speech provider. A question you dictate to the
  assistant goes to the assistant's provider, as a typed one does.
- Text is sent on only after the provider's final transcription has arrived, not on release of
  the key.
