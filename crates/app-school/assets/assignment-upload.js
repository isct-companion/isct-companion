// Core uploads the files itself, over the token, into the draft area this
// page names; the script only reads that area's id, shows a status line and
// lists the files again in place. Reloading would make a new draft area.
(request => {
  const STATUS = 'isct-assignment-upload-status';
  if (request.cancelRequest) {
    // A cancel can reach the UI thread before the probe evaluation.
    (globalThis.__isctCancelledAssignmentUploads ??= new Set()).add(request.cancelRequest);
    if (globalThis.__isctAssignmentUpload === request.cancelRequest) document.getElementById(STATUS)?.remove();
    return;
  }
  const none = JSON.stringify(null);
  if (globalThis.__isctCancelledAssignmentUploads?.has(request.request)) return none;
  const target = new URL(request.url);
  const here = new URL(location.href);
  const matches = here.searchParams.getAll('id').length === 1 && here.searchParams.getAll('action').length === 1 &&
    here.origin === target.origin && here.pathname === target.pathname &&
    here.searchParams.get('id') === target.searchParams.get('id') &&
    here.searchParams.get('action') === 'editsubmission' &&
    (!request.scoped || (here.searchParams.getAll('isctDraftRequest').length === 1 &&
      here.searchParams.get('isctDraftRequest') === request.request));
  if (!matches) return none;
  const input = document.querySelector('input[name="files_filemanager"]');
  const show = () => {
    let status = document.getElementById(STATUS);
    if (!status) {
      status = document.createElement('p');
      status.setAttribute('role', 'status');
      status.id = STATUS;
      (input?.form || document.body).prepend(status);
    }
    status.textContent = request.status;
  };
  if (request.mode === 'probe') {
    const draft = Number(input?.value);
    if (!input?.form || input.disabled || input.closest('.disabled') || !Number.isSafeInteger(draft) || draft <= 0) {
      return none;
    }
    globalThis.__isctAssignmentUpload = request.request;
    show();
    return JSON.stringify({ draft });
  }
  if (globalThis.__isctAssignmentUpload !== request.request) return;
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
