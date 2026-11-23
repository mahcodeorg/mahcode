const state = document.getElementById("state");
const label = document.getElementById("label");
const error = document.getElementById("error");
const stop = document.getElementById("stop");
const stopped = document.getElementById("stopped");
let tabId = null;

function render(status) {
  status = status || { connected: false, error: chrome.runtime.lastError && chrome.runtime.lastError.message };
  state.className = status.connected ? "ok" : "bad";
  label.textContent = status.connected ? "Connected to mahcode" : "Not connected";
  // Stop is offered on tabs of an agent's tab group.
  stop.hidden = !(status.connected && status.session);
  error.innerHTML = "";
  if (!status.connected) {
    error.textContent = `${status.error || "The native host did not start."} Run `;
    const code = document.createElement("code");
    code.textContent = "mahcode browser install";
    error.append(code, " then ");
    const doctor = document.createElement("code");
    doctor.textContent = "mahcode browser doctor";
    error.append(doctor, ".");
  }
}

function refresh() {
  chrome.runtime.sendMessage({ type: "status", tabId }, render);
}

chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
  tabId = tabs && tabs[0] ? tabs[0].id : null;
  refresh();
});
stop.addEventListener("click", () => {
  stop.disabled = true;
  stopped.textContent = "Stopping…";
  chrome.runtime.sendMessage({ type: "stop", tabId }, (reply) => {
    stop.disabled = false;
    stopped.textContent = reply && reply.ok ? "Stopped. The agent's turn was cancelled." : (reply && reply.error) || "Stop failed.";
  });
});
document.getElementById("reconnect").addEventListener("click", () => {
  label.textContent = "reconnecting…";
  chrome.runtime.sendMessage({ type: "reconnect" }, render);
});
