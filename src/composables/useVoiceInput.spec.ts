import { describe, expect, it } from "vitest";
import { useVoiceInput } from "./useVoiceInput";

describe("useVoiceInput", () => {
  it("reports unsupported gracefully when SpeechRecognition is absent", () => {
    const voice = useVoiceInput(() => {});
    expect(voice.supported.value).toBe(false);
    voice.toggle();
    expect(voice.listening.value).toBe(false);
    expect(voice.voiceError.value).toContain("not supported");
  });
});
