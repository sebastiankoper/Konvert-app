import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api } from "../api";
import { useApp } from "../context";
import { useT } from "../i18n";
import { shortPath } from "../labels";
import type { Settings } from "../types";
import type { UpdaterApi } from "../Updater";
import { Segmented, Switch } from "../ui";

const isWindows = navigator.userAgent.includes("Windows");

export function SettingsView({ updater }: { updater: UpdaterApi }) {
  const t = useT();
  const app = useApp();
  const s = app.settings;
  const [details, setDetails] = useState(false);
  const bundled = app.engines.some((e) => e.bundled);
  const engines = bundled ? app.engines.filter((e) => e.available) : app.engines;

  const pickDir = async () => {
    const sel = await open({ directory: true, title: t.common.folderPick });
    if (typeof sel === "string") app.updateSettings({ outputDir: sel });
  };

  return (
    <>
      <div className="head">
        <div className="grow">
          <h1>{t.settings.title}</h1>
          <p className="sub">{t.settings.sub}</p>
        </div>
      </div>
      <section className="card settings">
        <div className="set-row">
          <div className="grow">
            <strong>{t.settings.theme}</strong>
            <span className="meta">{t.settings.themeHint}</span>
          </div>
          <Segmented<Settings["theme"]>
            label={t.settings.theme}
            value={s.theme}
            onChange={(theme) => app.updateSettings({ theme })}
            options={[
              ["light", t.settings.light],
              ["dark", t.settings.dark],
              ["system", t.settings.system],
            ]}
          />
        </div>
        <div className="set-row">
          <div className="grow">
            <strong>{t.settings.language}</strong>
            <span className="meta">{t.settings.languageHint}</span>
          </div>
          <Segmented<Settings["language"]>
            label={t.settings.language}
            value={s.language}
            onChange={(language) => app.updateSettings({ language })}
            options={[
              ["pl", "Polski"],
              ["en", "English"],
            ]}
          />
        </div>
        <div className="set-row">
          <div className="grow">
            <strong>{t.settings.explorer}</strong>
            <span className="meta">{t.settings.explorerHint}</span>
            <span className="meta">{isWindows ? t.settings.explorerWin11 : t.settings.explorerOnlyWindows}</span>
          </div>
          <Switch label={t.settings.explorer} checked={s.explorerMenu} onChange={(explorerMenu) => app.updateSettings({ explorerMenu })} />
        </div>
        <div className="set-row">
          <div className="grow">
            <strong>{t.settings.output}</strong>
            <span className="meta">{t.settings.outputHint}</span>
          </div>
          <button className="link" onClick={pickDir} title={s.outputDir ?? undefined}>
            {s.outputDir ? shortPath(s.outputDir) : t.common.nextToOriginal}
          </button>
          {s.outputDir && (
            <button className="link muted" onClick={() => app.updateSettings({ outputDir: null })}>
              ({t.common.reset})
            </button>
          )}
        </div>
        <div className="set-row">
          <div className="grow">
            <strong>{t.settings.updates}</strong>
            <span className="meta">{t.settings.updatesHint}</span>
          </div>
          <label className="inline-switch">
            <span className="meta">{t.settings.checkOnStart}</span>
            <Switch label={t.settings.checkOnStart} checked={s.checkUpdates} onChange={(checkUpdates) => app.updateSettings({ checkUpdates })} />
          </label>
          <button className="btn small" disabled={updater.busy} onClick={updater.check}>
            {updater.checking ? t.nav.checking : t.settings.checkNow}
          </button>
        </div>
        <div className="set-row">
          <div className="grow">
            <strong>{t.settings.engines}</strong>
            <span className="meta">{bundled ? t.settings.enginesBundled : t.settings.enginesSystem}</span>
          </div>
          {!bundled && (
            <button className="btn small" onClick={async () => app.setEngines(await api.redetectEngines())}>
              {t.settings.redetect}
            </button>
          )}
          <button className="btn small" onClick={() => setDetails((v) => !v)} aria-expanded={details}>
            {details ? t.settings.hide : t.settings.details}
          </button>
        </div>
        {details && (
          <ul className="engines">
            {engines.map((e) => (
              <li key={e.id} className={e.available ? "ok" : "missing"}>
                <span className="dot" />
                <span className="engine-name">{e.name}</span>
                <span className="meta">{t.settings.conversions(e.conversionCount)}</span>
                <span className="engine-path meta" title={e.path ?? undefined}>
                  {!e.available ? t.settings.notFound : e.path === "builtin" || e.bundled ? t.settings.builtin : e.path}
                </span>
                {!e.available && e.homepage && (
                  <a
                    href={e.homepage}
                    onClick={(ev) => {
                      ev.preventDefault();
                      openUrl(e.homepage);
                    }}
                  >
                    {t.settings.download}
                  </a>
                )}
              </li>
            ))}
          </ul>
        )}
      </section>
    </>
  );
}
