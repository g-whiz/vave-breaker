// It stands apart from main.js, so that it can say when that file does not load.
addEventListener(
  "error",
  ({ target }) => {
    const startButton = document.getElementById("start");
    if (!startButton?.classList.contains("loading")) return;
    if (target !== window && target.localName !== "script") return;
    const statusLine = document.getElementById("status");
    statusLine.classList.add("warning");
    statusLine.textContent = "The simulation did not load. Reload the page.";
    startButton.classList.remove("loading");
    startButton.textContent = "Not loaded";
  },
  { capture: true },
);
