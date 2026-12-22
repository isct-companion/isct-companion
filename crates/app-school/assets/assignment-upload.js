// Core uploads the files itself, over the token, into the draft area this
// page names; the script only reads that area's id, shows a status line and
// lists the files again in place. Reloading would make a new draft area.
(request => {
  const STATUS = 'isct-assignment-upload-status';
  const none = JSON.stringify(null);
  // The address names the one upload its page takes.
  if (new URL(location.href).searchParams.get('isctDraftRequest') !== request.request) return none;
  const input = document.querySelector('input[name="files_filemanager"]');
  const show = () => {
    let status = document.getElementById(STATUS);
    if (!status) {
      status = document.createElement('p');
      status.setAttribute('role', 'status');
      status.id = STATUS;
      (input?.form || document.querySelector('#region-main') || document.body).prepend(status);
    }
    status.textContent = request.status;
  };
  if (request.mode === 'stop') {
    // A stop can reach the UI thread before the probe it ends.
    globalThis.__isctAssignmentUploadStopped = true;
    show();
    return;
  }
  if (globalThis.__isctAssignmentUploadStopped) return none;
  if (request.mode === 'probe') {
    globalThis.__isctAssignmentUpload = true;
    const draft = Number(input?.value);
    if (!input?.form || input.disabled || input.closest('.disabled') || !Number.isSafeInteger(draft) || draft <= 0) {
      return none;
    }
    show();
    return JSON.stringify({ draft });
  }
  // Another document at the same address, after a reload, has a draft area of its own.
  if (!globalThis.__isctAssignmentUpload) return;
  show();
  // Moodle keeps no handle on its file manager; the path bar's root folder
  // is the one control that fetches the list again, and only outside the
  // tree view.
  const area = input?.closest('.fitem')?.querySelector('.filemanager');
  if (!area) return;
  let observer, timer;
  const refresh = () => {
    if (!area.classList.contains('fm-loaded') || area.classList.contains('fm-updating')) return;
    observer.disconnect();
    clearTimeout(timer);
    if (!area.querySelector('.fp-path-folder-name')) area.querySelector('.fp-vb-icons')?.click();
    area.querySelector('.fp-path-folder-name')?.click();
  };
  observer = new MutationObserver(refresh);
  observer.observe(area, { attributes: true, attributeFilter: ['class'] });
  timer = setTimeout(() => observer.disconnect(), 15000);
  refresh();
})
