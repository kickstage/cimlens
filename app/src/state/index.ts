/**
 * What the window holds and what can be done in it. There is one window per webview, so the state is one
 * store of the module; components read it with `useApp`, and everything that changes it is a function here.
 * Those functions read the store as it is when they get to the line (`s()`), also after an `await`.
 */
export { type Profile, type Summary, type Opened, type ModelOrigin, type Prop, type Missing, type Problem, type Validation, type RuleProgress, allProblems, clock, type Fragment, type Ref, type Incoming, type Detail, type ClassCount, type Stop, type Page, type PageTab, type Sheet } from "./types";
export { TABS, useApp, searchBox, pane, project, profileTip, schemaTitle, hasSchema, holds, inSchema, filtering, inProblems, view, boxText, detail, problemsOf, profileOn, unset, overlay, setTab, setStandards, setSettings, setPalette, setAbout, setRulesDialog, setChangesDialog, showChanges, setRuleNote, setRuleRunDialog, setRenaming, setXmlOf, setSourceForm, setPluginForm, setPluginDone, setStudioForm, setRefAt, setRefNew, setAdding, setMode, toggleUnset, refreshStudio, refreshUpdate } from "./store";
export { show, switchMode, pageTitle, switchTab, newTab, closeTab, renameTab, wasDragged, dragTab, tabMenu, visit, select, define, showTable, showProblemsTable, showStudio, showQuery } from "./pages";
export { endComparison, showXml, showPage, offeredPages, pointOut, objectMenu, SHOW_CLASS, DEFINE_CLASS, SHOW_ATTRIBUTE, DEFINE_ATTRIBUTE, classMenu, defMenu, problemMenu, addMenu, projectMenu, step } from "./menus";
export { saveWorkspace, open, openStudio, askSource, openSource, shownObject, runPlugin, hostOf, addKept } from "./files";
export { studioRun, studioTry, studioStep, studioSelect, openForm, defineFromData, defineOne, submitForm, studioHooks, exportProject, importProject, removeProject, enableProject, dropProfile, openProject, showProblemsOf, reloadSchema, standardsChanged, runRules, stopRules } from "./studio";
export { browse, refresh, type, pickClass, toggleSheet, toggleProfile, clearScope, refineFilter, goTo, listClass, popup, copy, schemaMenu } from "./list";
export { edited, editText, startEdit, stopEdit, draft, commit, startAdd, commitAdd, restructured, restructure, propMenu } from "./edit";
export { dataName, docName, stem, browseWorkspace, dragSplit, showOrphans, askSharing, share, start } from "./window";
