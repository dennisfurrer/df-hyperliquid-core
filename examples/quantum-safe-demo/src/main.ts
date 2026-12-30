import "./tokens.css";
import "./styles.css";
import { onDraw, refresh, restore, run } from "./actions";
import { listen } from "./log";
import { open, render } from "./view";
import init from "./wasm/demo";

const app = document.querySelector<HTMLDivElement>("#app");

function draw(): void {
  if (app) app.innerHTML = render();
}

app?.addEventListener("click", (event) => {
  const help = (event.target as Element).closest<HTMLButtonElement>("[data-help]");
  if (help?.dataset.help) {
    const key = help.dataset.help;
    if (open.has(key)) open.delete(key);
    else open.add(key);
    draw();
    return;
  }
  const button = (event.target as Element).closest<HTMLButtonElement>("[data-action]");
  if (button && !button.disabled && button.dataset.action) void run(button.dataset.action);
});

onDraw(draw);
listen(draw);
draw();
void (async () => {
  await init();
  restore();
  draw();
  await refresh("post");
})();
