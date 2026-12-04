const status = document.getElementById("loading");
const ready = new MutationObserver(() => {
  if (document.querySelector("canvas")) {
    status.hidden = true;
    ready.disconnect();
  }
});
ready.observe(document.body, { childList: true });
try {
  const { default: init } = await import("./collect_metadata_gpui.js");
  await init();
} catch (error) {
  ready.disconnect();
  status.hidden = false;
  status.textContent = "工作台启动失败：" + (error.message || error);
}
