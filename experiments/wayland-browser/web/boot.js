try {
  const { default: start } = await import("./pkg/desktop.js");
  await start();
} catch (error) {
  const status = document.querySelector("#connection-status");
  status.dataset.state = "error";
  status.textContent = "Unable to start workspace";
  console.error(error);
}
