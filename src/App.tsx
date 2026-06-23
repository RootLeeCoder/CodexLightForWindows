import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./App.css";

type CodexState = "working" | "needs_input" | "done" | "idle";
type Language = "zh" | "en";

type StatusSnapshot = {
  state: CodexState;
  displayState: CodexState;
  label: string;
  updatedAt: number | null;
  ageSeconds: number | null;
  raw: string | null;
  statusPath: string;
  opacity: number;
  timedOut: boolean;
};

type SetupSnapshot = {
  codexHome: string;
  configPath: string;
  hooksPath: string;
  statusPath: string;
  hooksFileExists: boolean;
  codexlightHooksInstalled: boolean;
  hooksDisabled: boolean;
  hookHelperPath: string;
  status: StatusSnapshot;
  autostartEnabled: boolean;
};

type Notice = {
  tone: "good" | "warn" | "bad";
  text: string;
};

const emptyStatus: StatusSnapshot = {
  state: "idle",
  displayState: "idle",
  label: "Idle",
  updatedAt: null,
  ageSeconds: null,
  raw: null,
  statusPath: "",
  opacity: 1,
  timedOut: false,
};

const emptySetup: SetupSnapshot = {
  codexHome: "",
  configPath: "",
  hooksPath: "",
  statusPath: "",
  hooksFileExists: false,
  codexlightHooksInstalled: false,
  hooksDisabled: false,
  hookHelperPath: "",
  status: emptyStatus,
  autostartEnabled: false,
};

const LANGUAGE_STORAGE_KEY = "codexlight.language";

type Copy = {
  states: Record<CodexState, string>;
  overlay: {
    setupNeeded: string;
    idleSubtitle: string;
    live: string;
  };
  settings: {
    title: string;
    currentState: string;
    updated: string;
    autostart: string;
    on: string;
    off: string;
    hookSetup: string;
    controls: string;
    controlsDetail: string;
    startWithWindows: string;
    autostartDefault: string;
    showOverlay: string;
    hideOverlay: string;
    testState: string;
    input: string;
    statusFile: string;
    hookHelper: string;
    rawStatus: string;
    noRawStatus: string;
    language: string;
    languageDetail: string;
  };
  health: {
    hooksDisabled: string;
    hooksDisabledDetail: string;
    setupNeeded: string;
    setupNeededDetail: string;
    ready: string;
    readyDetail: string;
  };
  requirements: {
    codexHome: string;
    resolving: string;
    hooksJson: string;
    hooksWillCreate: string;
    codexlightHooks: string;
    installed: string;
    missing: string;
    featureFlag: string;
    disabledInConfig: string;
    enabledByDefault: string;
  };
  actions: {
    installRepair: string;
    uninstall: string;
    openHome: string;
    recheck: string;
  };
  trust: {
    title: string;
    detail: string;
  };
  notices: {
    hooksInstalled: string;
    hooksRemoved: string;
    homeOpened: string;
    rechecked: string;
    autostartEnabled: string;
    autostartDisabled: string;
  };
  age: {
    noStatus: string;
    justNow: string;
    secondsAgo: (age: number) => string;
    minutesAgo: (minutes: number) => string;
    hoursAgo: (hours: number) => string;
  };
};

const copy: Record<Language, Copy> = {
  zh: {
    states: {
      working: "工作中",
      needs_input: "等待输入",
      done: "已完成",
      idle: "空闲",
    },
    overlay: {
      setupNeeded: "需要设置",
      idleSubtitle: "CodexLight",
      live: "实时",
    },
    settings: {
      title: "让 Windows Codex 状态始终可见。",
      currentState: "当前状态",
      updated: "更新时间",
      autostart: "开机启动",
      on: "开启",
      off: "关闭",
      hookSetup: "钩子设置",
      controls: "控制",
      controlsDetail: "保持悬浮窗安静、可见，并按你的习惯启动。",
      startWithWindows: "随 Windows 启动",
      autostartDefault: "默认关闭。",
      showOverlay: "显示悬浮窗",
      hideOverlay: "隐藏悬浮窗",
      testState: "测试状态",
      input: "输入",
      statusFile: "状态文件",
      hookHelper: "钩子助手",
      rawStatus: "原始状态",
      noRawStatus: "还没有状态文件",
      language: "语言",
      languageDetail: "界面语言会立即应用到设置页和悬浮窗。",
    },
    health: {
      hooksDisabled: "钩子已禁用",
      hooksDisabledDetail: "`[features].hooks = false` 已写入 config.toml。",
      setupNeeded: "需要设置",
      setupNeededDetail: "安装 CodexLight 钩子，然后在 Codex 里信任它们。",
      ready: "已就绪",
      readyDetail: "CodexLight 钩子已安装到当前 Windows Codex 目录。",
    },
    requirements: {
      codexHome: "Codex 目录",
      resolving: "正在解析...",
      hooksJson: "hooks.json",
      hooksWillCreate: "安装时会自动创建",
      codexlightHooks: "CodexLight 钩子",
      installed: "已安装",
      missing: "缺失",
      featureFlag: "Codex 钩子开关",
      disabledInConfig: "config.toml 中已禁用",
      enabledByDefault: "默认开启",
    },
    actions: {
      installRepair: "安装 / 修复钩子",
      uninstall: "卸载钩子",
      openHome: "打开 Codex 目录",
      recheck: "重新检查",
    },
    trust: {
      title: "最后一步",
      detail: "在 Codex 中运行 /hooks，并信任 CodexLight 命令钩子。",
    },
    notices: {
      hooksInstalled: "CodexLight 钩子已安装。",
      hooksRemoved: "CodexLight 钩子已移除。",
      homeOpened: "已打开 Codex 目录。",
      rechecked: "设置已重新检查。",
      autostartEnabled: "已开启开机启动。",
      autostartDisabled: "已关闭开机启动。",
    },
    age: {
      noStatus: "暂无状态",
      justNow: "刚刚",
      secondsAgo: (age) => `${age} 秒前`,
      minutesAgo: (minutes) => `${minutes} 分钟前`,
      hoursAgo: (hours) => `${hours} 小时前`,
    },
  },
  en: {
    states: {
      working: "Working",
      needs_input: "Needs Input",
      done: "Done",
      idle: "Idle",
    },
    overlay: {
      setupNeeded: "Setup needed",
      idleSubtitle: "CodexLight",
      live: "Live",
    },
    settings: {
      title: "Windows Codex status, kept in view.",
      currentState: "Current state",
      updated: "Updated",
      autostart: "Autostart",
      on: "On",
      off: "Off",
      hookSetup: "Hook Setup",
      controls: "Controls",
      controlsDetail: "Keep the overlay quiet, visible, and available on your terms.",
      startWithWindows: "Start with Windows",
      autostartDefault: "Default is off.",
      showOverlay: "Show Overlay",
      hideOverlay: "Hide Overlay",
      testState: "Test state",
      input: "Input",
      statusFile: "Status file",
      hookHelper: "Hook helper",
      rawStatus: "Raw status",
      noRawStatus: "No status file yet",
      language: "Language",
      languageDetail: "Applies immediately to Settings and the overlay.",
    },
    health: {
      hooksDisabled: "Hooks disabled",
      hooksDisabledDetail: "`[features].hooks = false` is set in config.toml.",
      setupNeeded: "Setup needed",
      setupNeededDetail: "Install the CodexLight hooks, then trust them inside Codex.",
      ready: "Ready",
      readyDetail: "CodexLight hooks are installed for your Windows Codex home.",
    },
    requirements: {
      codexHome: "Codex home",
      resolving: "Resolving...",
      hooksJson: "hooks.json",
      hooksWillCreate: "Will be created on install",
      codexlightHooks: "CodexLight hooks",
      installed: "Installed",
      missing: "Missing",
      featureFlag: "Codex feature flag",
      disabledInConfig: "Disabled in config.toml",
      enabledByDefault: "Enabled by default",
    },
    actions: {
      installRepair: "Install / Repair Hooks",
      uninstall: "Uninstall Hooks",
      openHome: "Open Codex Home",
      recheck: "Recheck",
    },
    trust: {
      title: "One last Codex step",
      detail: "Run /hooks in Codex and trust the CodexLight command hooks.",
    },
    notices: {
      hooksInstalled: "CodexLight hooks installed.",
      hooksRemoved: "CodexLight hooks removed.",
      homeOpened: "Opened Codex home.",
      rechecked: "Setup rechecked.",
      autostartEnabled: "Autostart enabled.",
      autostartDisabled: "Autostart disabled.",
    },
    age: {
      noStatus: "No status",
      justNow: "Just now",
      secondsAgo: (age) => `${age}s ago`,
      minutesAgo: (minutes) => `${minutes}m ago`,
      hoursAgo: (hours) => `${hours}h ago`,
    },
  },
};

function getInitialLanguage(): Language {
  return localStorage.getItem(LANGUAGE_STORAGE_KEY) === "en" ? "en" : "zh";
}

function App() {
  const mode = window.location.hash === "#settings" ? "settings" : "overlay";
  const [setup, setSetup] = useState<SetupSnapshot>(emptySetup);
  const [status, setStatus] = useState<StatusSnapshot>(emptyStatus);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [language, setLanguageState] = useState<Language>(getInitialLanguage);

  useEffect(() => {
    void refresh();
    void invoke("set_language", { language });

    const unlistenSetup = listen<SetupSnapshot>("setup://changed", (event) => {
      setSetup(event.payload);
      setStatus(event.payload.status);
    });
    const unlistenStatus = listen<StatusSnapshot>("status://changed", (event) => {
      setStatus(event.payload);
    });
    const unlistenLanguage = listen<Language>("language://changed", (event) => {
      setLanguageState(event.payload === "en" ? "en" : "zh");
    });

    return () => {
      void unlistenSetup.then((unlisten) => unlisten());
      void unlistenStatus.then((unlisten) => unlisten());
      void unlistenLanguage.then((unlisten) => unlisten());
    };
  }, []);

  useEffect(() => {
    if (mode === "settings") {
      void getCurrentWindow().setTitle(
        language === "zh" ? "CodexLight 设置" : "CodexLight Settings",
      );
    }
  }, [language, mode]);

  function setLanguage(nextLanguage: Language) {
    localStorage.setItem(LANGUAGE_STORAGE_KEY, nextLanguage);
    setLanguageState(nextLanguage);
    void invoke("set_language", { language: nextLanguage });
    void emit("language://changed", nextLanguage);
  }

  async function refresh() {
    const snapshot = await invoke<SetupSnapshot>("get_setup_snapshot");
    setSetup(snapshot);
    setStatus(snapshot.status);
  }

  if (mode === "overlay") {
    return <Overlay status={status} setup={setup} language={language} />;
  }

  return (
    <Settings
      setup={setup}
      status={status}
      language={language}
      notice={notice}
      onLanguageChange={setLanguage}
      onNotice={setNotice}
      onRefresh={refresh}
    />
  );
}

function Overlay({
  status,
  setup,
  language,
}: {
  status: StatusSnapshot;
  setup: SetupSnapshot;
  language: Language;
}) {
  const state = setup.codexlightHooksInstalled && !setup.hooksDisabled ? status.displayState : "idle";
  const t = copy[language];
  const label = setup.codexlightHooksInstalled ? statusLabel(state, language) : t.overlay.setupNeeded;

  return (
    <main
      className={`overlay-shell state-${state}`}
      style={{ opacity: status.opacity }}
      data-tauri-drag-region
      onMouseDown={() => {
        void getCurrentWindow().startDragging();
      }}
    >
      <div className="overlay-glow" />
      <div className="status-orb">
        <span />
      </div>
      <div className="overlay-copy">
        <strong>{label}</strong>
        <span>{state === "idle" ? t.overlay.idleSubtitle : ageText(status.ageSeconds, language)}</span>
      </div>
      <div className="overlay-tag">CodexLight</div>
    </main>
  );
}

function Settings({
  setup,
  status,
  language,
  notice,
  onLanguageChange,
  onNotice,
  onRefresh,
}: {
  setup: SetupSnapshot;
  status: StatusSnapshot;
  language: Language;
  notice: Notice | null;
  onLanguageChange: (language: Language) => void;
  onNotice: (notice: Notice | null) => void;
  onRefresh: () => Promise<void>;
}) {
  const t = copy[language];
  const setupHealth = useMemo(() => {
    if (setup.hooksDisabled) {
      return {
        label: t.health.hooksDisabled,
        tone: "bad" as const,
        detail: t.health.hooksDisabledDetail,
      };
    }
    if (!setup.codexlightHooksInstalled) {
      return {
        label: t.health.setupNeeded,
        tone: "warn" as const,
        detail: t.health.setupNeededDetail,
      };
    }
    return {
      label: t.health.ready,
      tone: "good" as const,
      detail: t.health.readyDetail,
    };
  }, [setup.codexlightHooksInstalled, setup.hooksDisabled, t]);

  async function runAction<T>(action: Promise<T>, success: string) {
    onNotice(null);
    try {
      await action;
      await onRefresh();
      onNotice({ tone: "good", text: success });
    } catch (error) {
      onNotice({ tone: "bad", text: String(error) });
    }
  }

  return (
    <main className="settings-shell">
      <section className="settings-hero">
        <div>
          <p className="product-kicker">CodexLight</p>
          <h1>{t.settings.title}</h1>
        </div>
        <div className="hero-actions">
          <LanguageSwitch language={language} onLanguageChange={onLanguageChange} />
          <StatusBadge tone={setupHealth.tone} label={setupHealth.label} />
        </div>
      </section>

      <section className="status-strip">
        <div>
          <span>{t.settings.currentState}</span>
          <strong>{statusLabel(status.displayState, language)}</strong>
        </div>
        <div>
          <span>{t.settings.updated}</span>
          <strong>{formatAge(status.ageSeconds, language)}</strong>
        </div>
        <div>
          <span>{t.settings.autostart}</span>
          <strong>{setup.autostartEnabled ? t.settings.on : t.settings.off}</strong>
        </div>
      </section>

      {notice && <div className={`notice ${notice.tone}`}>{notice.text}</div>}

      <section className="settings-grid">
        <div className="primary-panel">
          <div className="section-heading">
            <h2>{t.settings.hookSetup}</h2>
            <p>{setupHealth.detail}</p>
          </div>

          <div className="requirements">
            <Requirement
              label={t.requirements.codexHome}
              value={setup.codexHome || t.requirements.resolving}
              ok={Boolean(setup.codexHome)}
            />
            <Requirement
              label={t.requirements.hooksJson}
              value={setup.hooksFileExists ? setup.hooksPath : t.requirements.hooksWillCreate}
              ok={setup.hooksFileExists}
              soft
            />
            <Requirement
              label={t.requirements.codexlightHooks}
              value={setup.codexlightHooksInstalled ? t.requirements.installed : t.requirements.missing}
              ok={setup.codexlightHooksInstalled}
            />
            <Requirement
              label={t.requirements.featureFlag}
              value={setup.hooksDisabled ? t.requirements.disabledInConfig : t.requirements.enabledByDefault}
              ok={!setup.hooksDisabled}
            />
          </div>

          <div className="actions">
            <button
              className="primary"
              onClick={() =>
                void runAction(invoke("install_hooks"), t.notices.hooksInstalled)
              }
            >
              {t.actions.installRepair}
            </button>
            <button
              onClick={() =>
                void runAction(invoke("uninstall_hooks"), t.notices.hooksRemoved)
              }
            >
              {t.actions.uninstall}
            </button>
            <button onClick={() => void runAction(invoke("open_codex_home"), t.notices.homeOpened)}>
              {t.actions.openHome}
            </button>
            <button onClick={() => void runAction(onRefresh(), t.notices.rechecked)}>{t.actions.recheck}</button>
          </div>

          <div className="trust-callout">
            <strong>{t.trust.title}</strong>
            <span>
              {language === "zh" ? (
                <>
                  在 Codex 中运行 <code>/hooks</code>，并信任 CodexLight 命令钩子。
                </>
              ) : (
                <>
                  Run <code>/hooks</code> in Codex and trust the CodexLight command hooks.
                </>
              )}
            </span>
          </div>
        </div>

        <aside className="side-panel">
          <div className="section-heading">
            <h2>{t.settings.controls}</h2>
            <p>{t.settings.controlsDetail}</p>
          </div>

          <div className="language-block">
            <span>
              <strong>{t.settings.language}</strong>
              <small>{t.settings.languageDetail}</small>
            </span>
            <LanguageSwitch language={language} onLanguageChange={onLanguageChange} compact />
          </div>

          <label className="switch-row">
            <span>
              <strong>{t.settings.startWithWindows}</strong>
              <small>{t.settings.autostartDefault}</small>
            </span>
            <input
              type="checkbox"
              checked={setup.autostartEnabled}
              onChange={(event) =>
                void runAction(
                  invoke("set_autostart", { enabled: event.currentTarget.checked }),
                  event.currentTarget.checked ? t.notices.autostartEnabled : t.notices.autostartDisabled,
                )
              }
            />
          </label>

          <div className="actions compact">
            <button onClick={() => void invoke("set_overlay_visible", { visible: true })}>
              {t.settings.showOverlay}
            </button>
            <button onClick={() => void invoke("set_overlay_visible", { visible: false })}>
              {t.settings.hideOverlay}
            </button>
          </div>

          <div className="state-tester">
            <span>{t.settings.testState}</span>
            <div className="tester-buttons">
              <button onClick={() => void invoke("write_test_status", { state: "working" })}>
                {t.states.working}
              </button>
              <button onClick={() => void invoke("write_test_status", { state: "needs_input" })}>
                {t.settings.input}
              </button>
              <button onClick={() => void invoke("write_test_status", { state: "done" })}>
                {t.states.done}
              </button>
            </div>
          </div>

          <dl className="paths">
            <div>
              <dt>{t.settings.statusFile}</dt>
              <dd>{setup.statusPath}</dd>
            </div>
            <div>
              <dt>{t.settings.hookHelper}</dt>
              <dd>{setup.hookHelperPath}</dd>
            </div>
            <div>
              <dt>{t.settings.rawStatus}</dt>
              <dd>{status.raw || t.settings.noRawStatus}</dd>
            </div>
          </dl>
        </aside>
      </section>
    </main>
  );
}

function LanguageSwitch({
  language,
  onLanguageChange,
  compact = false,
}: {
  language: Language;
  onLanguageChange: (language: Language) => void;
  compact?: boolean;
}) {
  return (
    <div className={`language-switch ${compact ? "compact" : ""}`} aria-label="Language">
      <button
        type="button"
        className={language === "zh" ? "active" : ""}
        onClick={() => onLanguageChange("zh")}
      >
        中文
      </button>
      <button
        type="button"
        className={language === "en" ? "active" : ""}
        onClick={() => onLanguageChange("en")}
      >
        English
      </button>
    </div>
  );
}

function Requirement({
  label,
  value,
  ok,
  soft = false,
}: {
  label: string;
  value: string;
  ok: boolean;
  soft?: boolean;
}) {
  return (
    <div className="requirement">
      <span className={`mini-dot ${ok ? "ok" : soft ? "soft" : "bad"}`} />
      <div>
        <strong>{label}</strong>
        <small>{value}</small>
      </div>
    </div>
  );
}

function StatusBadge({ tone, label }: { tone: Notice["tone"]; label: string }) {
  return <div className={`status-badge ${tone}`}>{label}</div>;
}

function statusLabel(state: CodexState, language: Language) {
  return copy[language].states[state];
}

function ageText(age: number | null, language: Language) {
  const t = copy[language];
  if (age === null) return t.overlay.live;
  if (age < 2) return t.age.justNow;
  if (age < 60) return t.age.secondsAgo(age);
  return t.age.minutesAgo(Math.floor(age / 60));
}

function formatAge(age: number | null, language: Language) {
  const t = copy[language];
  if (age === null) return t.age.noStatus;
  if (age < 2) return t.age.justNow;
  if (age < 60) return t.age.secondsAgo(age);
  const minutes = Math.floor(age / 60);
  if (minutes < 60) return t.age.minutesAgo(minutes);
  return t.age.hoursAgo(Math.floor(minutes / 60));
}

export default App;
