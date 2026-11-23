const state = document.getElementById("state");
const label = document.getElementById("label");
const error = document.getElementById("error");

function render(status) {
  state.className = status.connected ? "ok" : "bad";
  label.textContent = status.connected ? "Connected to mahcode" : "Not connected";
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

chrome.runtime.sendMessage({ type: "status" }, render);
document.getElementById("reconnect").addEventListener("click", () => {
  label.textContent = "reconnecting…";
  chrome.runtime.sendMessage({ type: "reconnect" }, render);
});
