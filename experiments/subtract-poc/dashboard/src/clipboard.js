const copy = document.getElementById("copy");
const activation = document.getElementById("activation");
const status = document.getElementById("copy-status");

if (navigator.clipboard) {
  copy.hidden = false;
  copy.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(activation.value);
      status.textContent = "Activation copied.";
    } catch {
      activation.focus();
      activation.select();
      status.textContent = "Press ⌘C to copy.";
    }
  });
}
