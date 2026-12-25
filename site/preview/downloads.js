// Share the latest release metadata between previews.
async function linkInstallers() {
  const host = window.parent
  host.jbRelease ??= host.fetch('https://api.github.com/repos/OpeOginni/job-assist/releases/latest')
    .then(response => response.ok ? response.json() : null)
    .catch(() => null)
  const release = await host.jbRelease
  if (!release) return
  for (const link of document.querySelectorAll('a[data-file]')) {
    const asset = release.assets.find(item => item.name.endsWith(link.dataset.file))
    if (asset) link.href = asset.browser_download_url
  }
}
for (const link of document.querySelectorAll('a[href^="https://github.com/"]')) {
  if (!link.target) link.target = '_top'
}
linkInstallers()
