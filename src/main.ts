import { createApp } from "vue";
import "@fontsource/google-sans-code/400.css";
import "@fontsource/google-sans-code/500.css";
import "@fontsource/google-sans-code/600.css";
import App from "./App.vue";
import "./style.css";

const app = createApp(App);
app.config.errorHandler = (err) => {
  const root = document.getElementById("app");
  if (root) {
    root.innerHTML = `<pre style="padding:16px;color:#f87171;background:#09090b;min-height:100vh;white-space:pre-wrap;">${String(err)}</pre>`;
  }
};
app.mount("#app");
