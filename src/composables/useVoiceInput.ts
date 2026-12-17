import { onUnmounted, ref } from "vue";

interface SpeechRecognitionResultEvent {
  results: ArrayLike<ArrayLike<{ transcript: string }>>;
}

interface SpeechRecognitionInstance {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult: ((ev: SpeechRecognitionResultEvent) => void) | null;
  onerror: ((ev: { error: string }) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
}

type SpeechRecognitionCtor = new () => SpeechRecognitionInstance;

export function useVoiceInput(onTranscript: (text: string) => void) {
  const win = window as unknown as {
    SpeechRecognition?: SpeechRecognitionCtor;
    webkitSpeechRecognition?: SpeechRecognitionCtor;
  };
  const Ctor = win.SpeechRecognition ?? win.webkitSpeechRecognition;

  const supported = ref(Boolean(Ctor));
  const listening = ref(false);
  const voiceError = ref<string | null>(null);
  let recognition: SpeechRecognitionInstance | null = null;

  function start() {
    if (!Ctor) {
      voiceError.value = "Voice input is not supported in this WebView.";
      return;
    }
    if (listening.value) return;

    voiceError.value = null;
    recognition = new Ctor();
    recognition.continuous = false;
    recognition.interimResults = true;
    recognition.lang = navigator.language || "en-US";

    recognition.onresult = (ev) => {
      let text = "";
      for (let i = 0; i < ev.results.length; i++) {
        text += ev.results[i][0]?.transcript ?? "";
      }
      if (text.trim()) {
        onTranscript(text.trim());
      }
    };
    recognition.onerror = (ev) => {
      voiceError.value = `Voice error: ${ev.error}`;
      listening.value = false;
    };
    recognition.onend = () => {
      listening.value = false;
    };

    try {
      recognition.start();
      listening.value = true;
    } catch (err) {
      voiceError.value = err instanceof Error ? err.message : String(err);
      listening.value = false;
    }
  }

  function stop() {
    if (!listening.value || !recognition) return;
    recognition.stop();
    listening.value = false;
  }

  function toggle() {
    if (listening.value) {
      stop();
    } else {
      start();
    }
  }

  onUnmounted(() => {
    stop();
  });

  return {
    supported,
    listening,
    voiceError,
    start,
    stop,
    toggle,
  };
}
