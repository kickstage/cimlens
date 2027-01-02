import { useEffect } from "react";
import { shortcut } from "./keys";
import XmlDialog from "./Xml";
import SourceDialog from "./Source";
import Ask from "./Ask";
import { dialogFor, Outcome } from "./Plugins";
import RefPicker from "./RefPicker";
import Compare from "./Compare";
import Changes from "./Changes";
import { StudioForm } from "./Studio";
import Palette from "./Palette";
import Rules from "./Rules";
import RuleRun from "./RuleRun";
import Standards from "./Standards";
import PluginManager from "./PluginManager";
import { Mcp, Sections, Updates, type Section } from "./Settings";
import { AskSharing } from "./Sharing";
import About from "./About";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";
import * as app from "./state";
import { useApp } from "./state";
import { Toolbar } from "./Toolbar";
import { Side } from "./Side";
import { PageTabs, StudioPages, DataPages } from "./Pages";
import { RunBar, StatusBar } from "./StatusBar";

const closePalette = () => app.setPalette(false);
const paletteDefine = (iri: string) => (app.setPalette(false), app.define(iri));
const paletteTable = (name: string) => (app.setPalette(false), app.showTable(name));

export default function App() {
  useEffect(() => app.start(), []);
  const shown = useApp((st) => !!st.opened || !!st.bare);
  return (
    <TooltipProvider delayDuration={500}>
      <div className="flex h-full flex-col">
        <Toolbar />
        {shown ? <Panes /> : <Welcome />}
        <RunBar />
        <Dialogs />
        <StatusBar />
      </div>
    </TooltipProvider>
  );
}

function Welcome() {
  const st = useApp();
  const w = st.waiting;
  return (
    <main className="flex flex-1 flex-col items-center justify-center gap-1 [&>p]:my-2">
      {st.loading ? (
        <p>Loading…</p>
      ) : (
        <>
          <h1 className="m-0 mb-2 text-[26px] font-semibold">{app.holds() ? app.docName() : "CIMlens"}</h1>
          {w ? (
            <>
              <p>The data of this workspace comes from {w.title}. Its changes are made on the data again once it is loaded.</p>
              <Button size="lg" onClick={() => app.askSource(w.id, w.values)}>
                Load from {w.title}…
              </Button>
            </>
          ) : (
            <>
              <p>Open CGMES 2.4.15 or 3.0 files: CIMXML, zip archives or whole folders.</p>
              <Button size="lg" onClick={app.browse}>
                Open files…
              </Button>
              <p className="text-muted-foreground">or drop them on this window</p>
              {st.sources.map((x) => (
                <Button key={x.id} variant="outline" onClick={() => app.open([`@${x.id}`])}>
                  Open from {x.title}…
                </Button>
              ))}
              <p className="!mt-7 max-w-[460px] text-center text-muted-foreground">A workspace keeps where the data is, what you changed and the profiles you write. Save it at any time ({shortcut("mod+S")}).</p>
              <Button variant="outline" onClick={app.browseWorkspace}>
                Open workspace…
              </Button>
              <p className="!mt-7 max-w-[460px] text-center text-muted-foreground">Or open the Studio without data, to read a standard and write profiles of your own:</p>
              <span className="flex gap-2">
                {st.bases.map((b) => (
                  <Button key={b.id} variant="outline" onClick={() => app.openStudio(b.id)}>
                    {b.title}
                  </Button>
                ))}
              </span>
            </>
          )}
        </>
      )}
      {st.error ? <p className="max-w-[640px] text-center text-destructive select-text">{st.error}</p> : null}
    </main>
  );
}

function Panes() {
  const leftWidth = useApp((st) => st.leftWidth);
  return (
    <main className="flex min-h-0 flex-1">
      <section className="flex min-w-0 flex-none flex-col" style={{ width: leftWidth }}>
        <Side />
      </section>
      <div className="w-[5px] flex-none cursor-col-resize border-l hover:bg-accent" onPointerDown={app.dragSplit} />
      <div className="flex min-w-0 flex-1 flex-col">
        <PageTabs />
        <section className="min-h-0 min-w-0 flex-1 overflow-auto" ref={(el) => void (app.pane.current = el)}>
          <StudioPages />
          <DataPages />
        </section>
      </div>
    </main>
  );
}

const closeSettings = () => app.setSettings(null);
const closeStandards = () => app.setStandards(false);
const pickSection = (section: Section) => app.setSettings({ section });

/** Whatever stands over the window: one at a time, each brought up by something chosen in it or in the menu. */
function Dialogs() {
  const st = useApp();
  const { opened, bare, settings } = st;
  /** The switch between the parts of the settings, as each part shows it. */
  const nav = <Sections at={settings?.section ?? "plugins"} onPick={pickSection} />;
  const Own = st.pluginOwn ? dialogFor(st.pluginOwn.key) : undefined;
  return (
    <>
      {st.sharing?.asking ? <AskSharing /> : null}
      {st.palette ? <Palette studio={st.mode === "studio"} onClose={closePalette} onPick={app.goTo} onDefine={paletteDefine} onTable={paletteTable} /> : null}
      {st.rulesDialog ? <Rules onClose={() => app.setRulesDialog(false)} onRun={app.runRules} onStandards={() => (app.setRulesDialog(false), app.setStandards(true))} /> : null}
      {st.ruleRunDialog && (st.ruleRun || st.ruleNote) ? <RuleRun /> : null}
      {st.xmlOf ? <XmlDialog label={st.xmlOf.label} tag={st.xmlOf.tag} files={st.xmlOf.files} onClose={() => app.setXmlOf(null)} /> : null}
      {st.refNew ? <RefPicker iri={st.refNew.iri} attribute={st.refNew.name} current={null} onClose={() => app.setRefNew(null)} onPick={(target) => app.commitAdd(st.refNew!, "", target)} /> : null}
      {st.refAt ? (
        <RefPicker prop={st.refAt.prop} attribute={st.refAt.name} current={st.refAt.target} onClose={() => app.setRefAt(null)} onPick={(target) => (target === st.refAt!.target ? app.setRefAt(null) : app.restructure("reference_set", { prop: st.refAt!.prop, target }))} />
      ) : null}
      {st.comparison ? <Compare result={st.comparison} onClose={app.endComparison} onGoTo={(res) => (app.endComparison(), app.goTo(res))} /> : null}
      {st.changesDialog ? <Changes state={st.edit} start={st.changesStart} onClose={() => app.setChangesDialog(false)} onChanged={app.edited} onRestructured={app.restructured} onGoTo={app.goTo} /> : null}
      {st.sourceForm ? <SourceDialog key={st.sourceForm.source.id} source={st.sourceForm.source} values={st.sourceForm.values} onClose={() => app.setSourceForm(null)} onOpen={(values) => app.openSource(st.sourceForm!.source.id, values)} /> : null}
      {st.pluginForm ? (
        <Ask
          key={st.pluginForm.key}
          title={st.pluginForm.title.replace(/…$/, "")}
          params={st.pluginForm.params}
          action={st.pluginForm.kind === "exporter" ? "Export…" : "Run"}
          progress="plugin-progress"
          onClose={() => app.setPluginForm(null)}
          onSubmit={(values) => app.runPlugin(st.pluginForm!, values)}
        />
      ) : null}
      {st.pluginOwn && Own ? <Own key={st.pluginOwn.key} host={app.hostOf(st.pluginOwn.key.split("/")[0])} object={app.shownObject()} /> : null}
      {st.pluginDone ? <Outcome title={st.pluginDone.title.replace(/…$/, "")} done={st.pluginDone.done} onClose={() => app.setPluginDone(null)} onGoTo={(res) => (app.setPluginDone(null), app.goTo(res))} /> : null}
      {st.studioForm ? <StudioForm key={JSON.stringify(st.studioForm)} form={st.studioForm} project={app.project()} choices={st.choices} onClose={() => app.setStudioForm(null)} onSubmit={app.submitForm} /> : null}
      {settings?.section === "standards" ? (
        <Standards nav={nav} inUse={opened?.summary.schema_packages ?? bare?.schema_packages ?? []} schema={app.schemaTitle() ?? ""} onClose={closeStandards} onChanged={app.standardsChanged} onOpenProject={app.hasSchema() ? app.openProject : undefined} />
      ) : null}
      {settings?.section === "plugins" ? <PluginManager key={settings.install ?? ""} nav={nav} install={settings.install} onSettings={(section) => pickSection(section as Section)} onClose={closeSettings} /> : null}
      {settings?.section === "mcp" ? <Mcp nav={nav} onClose={closeSettings} /> : null}
      {settings?.section === "updates" ? <Updates nav={nav} onClose={closeSettings} onLook={() => (app.setSettings(null), app.setAbout({ look: true }))} /> : null}
      {st.about ? <About look={st.about.look} onClose={() => (app.setAbout(null), app.refreshUpdate())} /> : null}
    </>
  );
}
