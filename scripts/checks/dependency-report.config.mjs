export const ecosystems = {
  cargo: "Cargo",
  npm: "Yarn",
  gradle: "Gradle",
  "gradle-wrapper": "Gradle",
  "github-actions": "GitHub Actions",
};

export default {
  // Lookup mode reads the checked-out manifests and their lockfiles.
  platform: "local",
  dryRun: "lookup",
  onboarding: false,
  enabledManagers: Object.keys(ecosystems),
  separateMajorMinor: false,
  ignoreDeps: [
    // Both Android libraries follow the Core SDK.
    "net.java.dev.jna:jna",
    "org.rustls:rustls-platform-verifier",
    // Changing the OCR build requires the private-photo replay.
    "optical-flow-lk",
    // This action moves with rust-toolchain.toml.
    "dtolnay/rust-toolchain",
  ],
  packageRules: [
    {
      // Tauri and wry own the minor and major versions of these native bindings.
      matchManagers: ["cargo"],
      matchPackageNames: ["windows", "windows-*", "objc2*", "block2"],
      allowedVersions: "~{{major}}.{{minor}}.0",
    },
    {
      // The Actions report tracks external actions and reusable workflow references.
      matchManagers: ["github-actions"],
      matchDepTypes: ["!action", "!workflow"],
      enabled: false,
    },
  ],
};
