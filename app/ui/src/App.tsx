// Prism Transcribe: projects, import, transcribe with progress, a read-only transcript, export, models. The editor is
// editor/Editor.tsx, de-identification deid.tsx, password protection and the data handling statement privacy.tsx.
import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Checkbox,
  Dialog,
  FieldError,
  Heading,
  Input,
  Label,
  Modal,
  ModalOverlay,
  NumberField,
  ProgressBar,
  Radio,
  RadioGroup,
  Switch,
  TextField,
} from 'react-aria-components';
import { open, save } from '@tauri-apps/plugin-dialog';
import {
  api,
  on,
  type SuiteApps,
  type ImportEvent,
  type ImportFields,
  type InstallEvent,
  type JobEvent,
  type MediaFile,
  type GpuStatus,
  type ModelStatus,
  type Progress,
  type ProjectView,
  type Queue,
  type QueueEvent,
  type QueueSummary,
  type Settings,
  type Transcript,
  type TrackMode,
  type NotLinked,
} from './api';
import { duration, FFMPEG_HOW, hms, IS_MAC, LOW_CONFIDENCE, oneAtATime, progressText, errorText, languageCode, modelsProblem, sentence } from './format';
import { Editor } from './editor/Editor';
import { DeidView } from './deid';
import { PrivacyDialog, UnlockPanel } from './privacy';
import { QueuePanel } from './queue';
import { ExportDialog } from './export';
import { HelpDialog } from './help';
import { UpdatesCard } from './updates';

const MEDIA_EXTENSIONS = ['wav', 'mp3', 'm4a', 'aac', 'flac', 'ogg', 'opus', 'wma', 'mp4', 'mov', 'mkv', 'avi', 'webm'];
const STATUS_WORDS: Record<MediaFile['status'], string> = {
  imported: 'Not transcribed',
  transcribing: 'Transcribing',
  transcribed: 'Transcribed',
  failed: 'Failed',
};

function message(e: unknown): string {
  return errorText(e);
}

export function App() {
  const [project, setProject] = useState<ProjectView | null>(null);
  const [models, setModels] = useState<ModelStatus | null>(null);
  const [ffmpegFound, setFfmpegFound] = useState<string | null>(null);
  const [settings, setSettings] = useState<Settings>({ offline: false });
  const [selected, setSelected] = useState<string | null>(null);
  const [transcript, setTranscript] = useState<Transcript | null>(null);
  const [job, setJob] = useState<{ id: string; progress: Progress | null } | null>(null);
  const [install, setInstall] = useState<InstallEvent | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  // Shown once: an NVIDIA graphics card, no GPU Voice Pack, and a heavy pack program that could use it.
  const [gpuNote, setGpuNote] = useState<string | null>(null);
  const [importPaths, setImportPaths] = useState<string[] | null>(null);
  const [importing, setImporting] = useState(0);
  const [newProject, setNewProject] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [editing, setEditing] = useState<{ file: MediaFile; transcript: Transcript } | null>(null);
  const [exporting, setExporting] = useState<MediaFile[] | null>(null);
  // After a PrismQDA or REFI-QDA export: open PrismQDA, or Prism Hub to install it (T7).
  const [handoff, setHandoff] = useState<SuiteApps | null>(null);
  const [details, setDetails] = useState<MediaFile | null>(null);
  const [removing, setRemoving] = useState<MediaFile | null>(null);
  const [deid, setDeid] = useState(false);
  const [privacy, setPrivacy] = useState(false);
  const [help, setHelp] = useState(false);
  // F1 opens Help anywhere.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'F1' && !e.ctrlKey && !e.altKey && !e.shiftKey) {
        e.preventDefault();
        setHelp(true);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
  const [queue, setQueue] = useState<Queue>({ state: 'idle', items: [] });
  const [summary, setSummary] = useState<QueueSummary | null>(null);
  // Command replies and events can arrive out of order: keep the newest queue.
  const takeQueue = useCallback((q: Queue) => setQueue((cur) => ((q.rev ?? 0) >= (cur.rev ?? 0) ? q : cur)), []);

  const refresh = useCallback(async () => {
    try {
      setProject(await api.projectView());
      // A failure whose cause is gone leaves the queue as well.
      takeQueue(await api.queue());
    } catch {
      /* no project open yet */
    }
  }, []);

  useEffect(() => {
    api.modelsStatus().then(setModels);
    api.ffmpegFound().then(setFfmpegFound, () => {});
    api.settings().then(setSettings);
    api.gpuStatus().then((g) => setGpuNote(g.note ?? null), () => {});
    refresh(); // a reloaded window finds the project the app still has open
    const offs = [
      on<JobEvent>('job', (e) => {
        if (e.finished) {
          setJob(null);
          if (e.error) setNotice(sentence(`Transcription failed: ${e.error}`));
          else if (e.cancelled) setNotice('Transcription cancelled. Transcribe again to carry on from where it stopped.');
          else setNotice('Transcription finished.');
          refresh();
          if (!e.cancelled && !e.error) api.transcript(e.id).then((t) => { setSelected(e.id); setTranscript(t); });
        } else {
          setJob({ id: e.id, progress: e.progress });
        }
      }),
      on<QueueEvent>('queue', (e) => {
        takeQueue(e.queue);
        if (e.summary) {
          setSummary(e.summary);
          const s = e.summary;
          setNotice(`The queue has finished: ${s.done.length} transcribed${s.failed.length ? `, ${s.failed.length} failed (${s.failed.map(([l]) => l).join(', ')})` : ''}.`);
        }
      }),
      on<ImportEvent>('import', (e) => {
        setImporting((n) => Math.max(0, n - 1));
        if (e.error) setNotice(sentence(`Could not import ${e.path}: ${e.error}`));
        else setNotice(`Imported ${e.path.split(/[\\/]/).pop()}.`);
        refresh();
      }),
      on<InstallEvent>('install', (e) => {
        setInstall(e.finished ? null : e);
        if (e.finished) {
          setNotice(
            e.error && /cancelled/.test(e.error)
              ? 'The download was cancelled. The files already checked are kept; download again to carry on.'
              : e.error
                ? sentence(`The models were not installed: ${e.error}`)
                : 'The models are installed and checked.',
          );
          api.modelsStatus().then(setModels);
        }
      }),
    ];
    return () => offs.forEach((p) => p.then((off) => off()));
  }, [refresh]);

  // Look at the speech models and FFmpeg again whenever the window comes back into focus. The start-up check alone
  // could stick: a folder that could not be read for a moment at start-up showed "not installed" until a restart.
  useEffect(() => {
    const recheck = oneAtATime(() => Promise.all([api.modelsStatus().then(setModels), api.ffmpegFound().then(setFfmpegFound), refresh()]));
    let off: (() => void) | undefined;
    let gone = false;
    import('@tauri-apps/api/window')
      .then(({ getCurrentWindow }) => getCurrentWindow().onFocusChanged(({ payload: focused }) => focused && recheck()))
      .then((u) => (gone ? u() : (off = u)))
      .catch(() => {});
    window.addEventListener('focus', recheck);
    return () => {
      gone = true;
      off?.();
      window.removeEventListener('focus', recheck);
    };
  }, []);

  useEffect(() => {
    if (!selected || project?.locked) return setTranscript(null);
    api.transcript(selected).then(setTranscript).catch(() => setTranscript(null));
  }, [selected, project?.locked]);

  const openProject = async () => {
    const dir = await open({ directory: true, title: 'Open a Prism Transcribe project folder' });
    if (typeof dir !== 'string') return;
    try {
      const p = await api.projectOpen(dir);
      setProject(p);
      setSummary(null);
      setSelected(null);
      setDeid(false);
      if (p.warnings.length) {
        const names = p.warnings.map(([id, c]) => `${p.files.find((f) => f.id === id)?.label ?? id} (${c.state === 'missing' ? 'missing' : 'changed since import'})`);
        setNotice(`Check these recordings: ${names.join(', ')}.`);
      }
    } catch (e) {
      setNotice(message(e));
    }
  };

  const startImport = async () => {
    const picked = await open({ multiple: true, title: 'Import recordings', filters: [{ name: 'Audio and video', extensions: MEDIA_EXTENSIONS }] });
    if (!picked) return;
    setImportPaths(Array.isArray(picked) ? picked : [picked]);
  };

  const chooseFile = async (f: MediaFile) => {
    const path = await open({ title: `The recording of ${f.label}`, filters: [{ name: 'Audio and video', extensions: MEDIA_EXTENSIONS }] });
    if (typeof path !== 'string') return;
    try {
      const p = await api.relinkMedia(f.id, path);
      setProject(p);
      takeQueue(await api.queue());
      const changed = p.warnings.some(([id, c]) => id === f.id && c.state === 'changed');
      setNotice(changed ? `${f.label} is linked, but this file is not the same as the one that was imported. Check that it is the right recording.` : `${f.label} is linked to ${path}.`);
    } catch (e) {
      setNotice(message(e));
    }
  };

  const openEditor = async (f: MediaFile) => {
    const t = await api.transcript(f.id);
    if (t) setEditing({ file: f, transcript: t });
  };

  // Every transcription goes through the queue (T8): Transcribe adds the file and runs the queue.
  const transcribe = async (f: MediaFile) => {
    try {
      takeQueue(await api.queueAdd([f.id], true));
    } catch (e) {
      setNotice(message(e));
    }
  };

  useEffect(() => {
    if (!project || project.locked) return;
    // A different project's queue replaces this one whatever its revision.
    api.queue().then(setQueue).catch(() => {});
  }, [project?.dir, project?.locked]);
  const queued = (id: string) => queue.items.some((i) => i.id === id && (i.state === 'waiting' || i.state === 'running' || i.state === 'held'));
  const missing = (id: string) => project?.missing.find(([m]) => m === id)?.[1] ?? null;
  // A transcription that failed can be tried again; a recording that is not there, or not linked, cannot be read.
  const notQueued =
    project?.files.filter(
      (f) => f.status !== 'transcribed' && !(f.status === 'failed' && !(f.duration > 0)) && !queued(f.id) && missing(f.id) === null && !project.not_linked.some(([id]) => id === f.id),
    ) ?? [];

  const remove = async (f: MediaFile, withTranscript: boolean) => {
    try {
      setProject(await api.removeMedia(f.id, withTranscript));
      takeQueue(await api.queue());
      if (selected === f.id) setSelected(null);
      setNotice(`${f.label} was taken out of the project${withTranscript ? ', and its transcript was deleted' : ''}. The recording itself was not touched${f.copied ? ', and its copy is still in the project\'s media folder' : ''}.`);
    } catch (e) {
      setNotice(message(e));
    }
  };

  const current = project?.files.find((f) => f.id === selected) ?? null;

  return (
    <div className="app">
      <header className="titlebar">
        <img src="./icon.svg" alt="" className="logo" />
        <h1>Prism Transcribe</h1>
        {project && <span className="project-name">{project.name}</span>}
        <div className="spacer" />
        {project && !project.locked && !editing && (
          <Button onPress={() => setDeid(!deid)} aria-pressed={deid}>
            De-identify
          </Button>
        )}
        {project && !project.locked && !editing && <Button onPress={() => setPrivacy(true)}>Privacy</Button>}
        <Button onPress={() => setNewProject(true)}>New project</Button>
        <Button onPress={openProject}>Open project</Button>
        <Button onPress={() => setSettingsOpen(true)}>Settings</Button>
        <Button onPress={() => setHelp(true)} aria-keyshortcuts="F1">
          Help
        </Button>
      </header>

      {notice && (
        <div className="notice" role="status">
          <span>{notice}</span>
          <Button className="quiet" onPress={() => setNotice(null)} aria-label="Dismiss the message">
            Dismiss
          </Button>
        </div>
      )}

      {gpuNote && (
        <div className="notice" role="status">
          <span>{gpuNote}</span>
          <Button
            className="quiet"
            onPress={() => {
              setGpuNote(null);
              api.gpuNoteDismiss().catch((e) => setNotice(message(e)));
            }}
            aria-label="Dismiss the GPU Voice Pack note"
          >
            Dismiss
          </Button>
        </div>
      )}

      {handoff && (
        <div className="notice handoff" role="status">
          <span>
            {handoff.prismqda
              ? 'In PrismQDA, import the .qdpx project: its recordings play from each turn. PrismQDA will read .prismtx once its reader is built.'
              : handoff.hub
                ? 'PrismQDA is not installed. Prism Hub installs it.'
                : 'PrismQDA is not installed. Install it through Prism Hub.'}
          </span>
          {handoff.prismqda && <Button onPress={() => api.suiteOpen('prismqda').catch((e) => setNotice(message(e)))}>Open PrismQDA</Button>}
          {!handoff.prismqda && handoff.hub && <Button onPress={() => api.suiteOpen('hub').catch((e) => setNotice(message(e)))}>Open Prism Hub</Button>}
          <Button className="quiet" onPress={() => setHandoff(null)} aria-label="Dismiss the PrismQDA message">
            Dismiss
          </Button>
        </div>
      )}

      {models && !models.installed && (
        <ModelsPanel models={models} settings={settings} install={install} onNotice={setNotice} onStatus={setModels} />
      )}

      {editing && project ? (
        <Editor
          file={editing.file}
          transcript={editing.transcript}
          onClose={() => {
            setEditing(null);
            setSelected(editing.file.id);
            api.transcript(editing.file.id).then(setTranscript);
          }}
          onSaved={() => {}}
          onNotice={setNotice}
        />
      ) : project?.locked ? (
        <UnlockPanel project={project} onUnlocked={setProject} />
      ) : project && deid ? (
        <DeidView
          project={project}
          onClose={() => setDeid(false)}
          onNotice={setNotice}
          onChanged={() => {
            refresh();
            if (selected) api.transcript(selected).then(setTranscript).catch(() => setTranscript(null));
          }}
        />
      ) : !project ? (
        <main className="empty">
          <h2>Start with a project</h2>
          <p>A project is one folder that holds your transcripts. The recordings stay where they are unless you choose to copy them in.</p>
          <div className="row">
            <Button className="primary" onPress={() => setNewProject(true)}>New project</Button>
            <Button onPress={openProject}>Open project</Button>
          </div>
        </main>
      ) : (
        <main className="workspace">
          <section className="files" aria-labelledby="files-heading">
            <div className="section-head">
              <h2 id="files-heading">Recordings</h2>
              <div className="row">
                {notQueued.length > 1 && (
                  <Button onPress={async () => takeQueue(await api.queueAdd(notQueued.map((f) => f.id), queue.state === 'running'))}>
                    Queue all {notQueued.length} untranscribed
                  </Button>
                )}
                {project.files.filter((f) => f.status === 'transcribed').length > 1 && (
                  <Button onPress={() => setExporting(project.files.filter((f) => f.status === 'transcribed'))}>Export all…</Button>
                )}
                <Button onPress={startImport}>Import…</Button>
              </div>
            </div>
            <QueuePanel queue={queue} files={project.files} summary={summary} onQueue={takeQueue} onNotice={setNotice} onDismissSummary={() => setSummary(null)} />
            <SharedProjectWarnings project={project} onProject={setProject} onNotice={setNotice} />
            {importing > 0 && <p className="hint" role="status">Importing {importing} file{importing === 1 ? '' : 's'}…</p>}
            {project.files.length === 0 ? (
              <p className="hint">No recordings yet. Import one to begin.</p>
            ) : (
              <ul className="file-list">
                {project.files.map((f) => (
                  <FileRow
                    key={f.id}
                    file={f}
                    selected={f.id === selected}
                    job={job?.id === f.id ? job : null}
                    busy={job !== null}
                    queued={queued(f.id)}
                    queueRunning={queue.state === 'running'}
                    modelsReady={!!models?.installed}
                    onSelect={() => setSelected(f.id)}
                    onTranscribe={() => transcribe(f)}
                    onCancel={() => api.cancel()}
                    onExport={() => setExporting([f])}
                    onEdit={() => openEditor(f)}
                    onDetails={() => setDetails(f)}
                    notLinked={project.not_linked.find(([id]) => id === f.id)?.[1] ?? null}
                    missing={missing(f.id)}
                    onChooseFile={() => chooseFile(f)}
                    onRemove={() => (f.status === 'transcribed' ? setRemoving(f) : remove(f, false))}
                  />
                ))}
              </ul>
            )}
          </section>
          <section className="transcript" aria-labelledby="transcript-heading">
            <h2 id="transcript-heading">{current ? current.label : 'Transcript'}</h2>
            {!current ? (
              <p className="hint">Choose a recording to see its transcript.</p>
            ) : !transcript ? (
              <p className="hint">{current.status === 'failed' ? current.duration > 0 ? sentence(`This recording could not be transcribed: ${current.error ?? 'the reason is not known'}`) : `${sentence(`This recording could not be imported: ${current.error ?? 'the reason is not known'}`)} Remove takes it out of the project.` : 'Not transcribed yet.'}</p>
            ) : (
              <TranscriptView transcript={transcript} expected={current.expected_speakers ?? null} />
            )}
          </section>
        </main>
      )}

      <footer className="statusbar">
        <span title={modelsProblem(models) ?? undefined}>{models ? (models.installed ? 'Speech models installed' : 'Speech models not installed') : '…'}</span>
        {settings.offline && (
          <span className="offline" title="Offline: Prism Transcribe makes no network calls">
            <span aria-hidden="true">🔒</span> Offline
          </span>
        )}
        {project?.protected && <span>{project.locked ? 'Transcripts sealed and locked' : 'Transcripts password protected'}</span>}
        {project && (
          <span title={ffmpegFound ? ffmpegFound : FFMPEG_HOW}>
            {ffmpegFound ? 'FFmpeg found: video can be imported' : 'No FFmpeg: video and some audio formats cannot be imported (see Settings)'}
          </span>
        )}
        {project && (
          <Button className="quiet" isDisabled={job !== null} onPress={() => api.cleanUp().then((n) => setNotice(`Removed ${n} temporary file(s).`), (e) => setNotice(message(e)))}>
            Clean up temporary files
          </Button>
        )}
      </footer>

      <NewProjectDialog
        isOpen={newProject}
        onClose={() => setNewProject(false)}
        onCreated={(p) => {
          setProject(p);
          setSelected(null);
          setNewProject(false);
        }}
        onError={setNotice}
      />
      <FieldsDialog
        paths={importPaths}
        file={null}
        onClose={() => setImportPaths(null)}
        onSave={async (fields, copy) => {
          const paths = importPaths ?? [];
          setImportPaths(null);
          setImporting((n) => n + paths.length);
          try {
            await api.importMedia(paths, fields, copy);
          } catch (e) {
            setImporting(0);
            setNotice(message(e));
          }
        }}
      />
      <FieldsDialog
        paths={null}
        file={details}
        onClose={() => setDetails(null)}
        onSave={async (fields) => {
          const f = details!;
          setDetails(null);
          try {
            setProject(await api.updateMedia(f.id, { ...fields, label: fields.label || f.label }));
          } catch (e) {
            setNotice(message(e));
          }
        }}
      />
      <ExportDialog
        files={exporting}
        projectName={project?.name ?? 'Transcripts'}
        onClose={() => setExporting(null)}
        onNotice={setNotice}
        onExported={(kind) => {
          if (kind === 'prismtx' || kind === 'qdpx') api.suiteApps().then(setHandoff);
        }}
      />
      <ModalOverlay isOpen={removing !== null} onOpenChange={(o) => !o && setRemoving(null)} isDismissable>
        <Modal>
          <Dialog role="alertdialog">
            <Heading slot="title">Remove {removing?.label} and its transcript?</Heading>
            <p>
              The transcript of {removing?.label}, with your corrections and its snapshots, is deleted from this project. This cannot be undone. Export it first if you may want it later.
            </p>
            <p>The recording itself is not touched.</p>
            <div className="row end">
              <Button autoFocus onPress={() => setRemoving(null)}>
                Keep it
              </Button>
              <Button
                onPress={() => {
                  const f = removing;
                  setRemoving(null);
                  if (f) remove(f, true);
                }}
              >
                Remove and delete the transcript
              </Button>
            </div>
          </Dialog>
        </Modal>
      </ModalOverlay>
      <HelpDialog isOpen={help} onClose={() => setHelp(false)} />
      {project && (
        <PrivacyDialog
          isOpen={privacy}
          project={project}
          settings={settings}
          onClose={() => setPrivacy(false)}
          onProject={(p) => {
            setProject(p);
            if (p.locked) {
              setDeid(false);
              setSelected(null);
            }
          }}
          onNotice={setNotice}
        />
      )}
      <SettingsDialog
        isOpen={settingsOpen}
        settings={settings}
        ffmpegFound={ffmpegFound}
        models={models}
        install={install}
        onNotice={setNotice}
        onModels={setModels}
        onClose={() => setSettingsOpen(false)}
        onSave={async (s) => {
          setSettings(await api.saveSettings(s));
          setModels(await api.modelsStatus());
          setFfmpegFound(await api.ffmpegFound()); // found or not, it shows in the status bar and here
          refresh();
          setSettingsOpen(false);
        }}
      />
    </div>
  );
}

/** What a project from elsewhere asks before it is used: recordings on this computer nobody here has agreed to, and a
 *  password that is gone. */
function SharedProjectWarnings(props: { project: ProjectView; onProject: (p: ProjectView) => void; onNotice: (s: string) => void }) {
  const { project } = props;
  const waiting = project.not_linked.filter(([, why]) => why === 'unconfirmed');
  const act = async (f: () => Promise<ProjectView>) => {
    try {
      props.onProject(await f());
    } catch (e) {
      props.onNotice(message(e));
    }
  };
  return (
    <>
      {project.protection_removed && (
        <div className="warning" role="alert">
          <p>
            This project had a password and no longer has one. If you did not turn it off, someone may have changed the project: ask whoever shared it.
            Nothing is saved until you decide, because it would be saved as plain text. A transcript that is still sealed is never replaced.
          </p>
          <div className="row">
            <Button onPress={() => act(api.acceptUnprotected)}>Go on without a password</Button>
          </div>
        </div>
      )}
      {waiting.length > 0 && (
        <div className="warning" role="alert">
          <p>
            This project names {waiting.length === 1 ? 'a recording' : `${waiting.length} recordings`} on this computer that {waiting.length === 1 ? 'has' : 'have'} not been
            used in it here before. If you know {waiting.length === 1 ? 'it' : 'them'}, say so once:
          </p>
          <ul>
            {waiting.map(([id, , place]) => (
              <li key={id}>
                {project.files.find((f) => f.id === id)?.label ?? id}: <span className="path">{place}</span>
              </li>
            ))}
          </ul>
          <div className="row">
            <Button onPress={() => act(() => api.agreeMedia(waiting.map(([, , place]) => place)))}>Use {waiting.length === 1 ? 'this recording' : 'these recordings'}</Button>
          </div>
        </div>
      )}
    </>
  );
}

function FileRow(props: {
  file: MediaFile;
  notLinked: NotLinked | null;
  /** Where the recording was expected, when it is not there. */
  missing: string | null;
  onChooseFile: () => void;
  selected: boolean;
  job: { progress: Progress | null } | null;
  busy: boolean;
  modelsReady: boolean;
  onSelect: () => void;
  onTranscribe: () => void;
  queued: boolean;
  queueRunning: boolean;
  onCancel: () => void;
  onExport: () => void;
  onEdit: () => void;
  onDetails: () => void;
  onRemove: () => void;
}) {
  const { file: f, job } = props;
  const p = progressText(job?.progress ?? null);
  const done = f.status === 'transcribed';
  // A failed import has nothing to transcribe; a failed transcription can be tried again.
  const importFailed = f.status === 'failed' && !(f.duration > 0);
  const transcribeWords = props.queued ? 'In the queue' : props.queueRunning ? 'Add to the queue' : done ? 'Transcribe again' : 'Transcribe';
  return (
    <li className={props.selected ? 'file selected' : 'file'}>
      <Button className="file-main" onPress={props.onSelect} aria-current={props.selected ? 'true' : undefined}>
        <span className="file-label">{f.label}</span>
        <span className="file-meta">
          {duration(f.duration)}
          {f.has_video ? ' · video' : ''}
          {f.expected_speakers ? ` · ${f.expected_speakers} speakers expected` : ''}
          {f.tracks && f.tracks !== 'mixed' ? ` · one ${f.tracks === 'tracks' ? 'track' : 'channel'} per person` : ''}
          {f.pack === 'heavy-1' ? ' · heavy pack' : ''} · {job ? 'Transcribing' : STATUS_WORDS[f.status]}
        </span>
      </Button>
      {job ? (
        <div className="job">
          <ProgressBar aria-label={`Transcribing ${f.label}`} value={p.value === null ? undefined : p.value * 100} isIndeterminate={p.value === null} valueLabel={p.text}>
            {({ percentage }) => (
              <>
                <span className="job-text">{p.text}</span>
                <div className="bar">
                  <div className="fill" style={{ width: p.value === null ? '30%' : `${percentage}%` }} />
                </div>
              </>
            )}
          </ProgressBar>
          <Button onPress={props.onCancel} aria-label={`Cancel transcribing ${f.label}`}>
            Cancel
          </Button>
        </div>
      ) : (
        <div className="row actions">
          {done && (
            <Button className="primary" onPress={props.onEdit} aria-label={`Edit ${f.label}`}>
              Edit
            </Button>
          )}
          {!importFailed && (
            <Button className={done ? undefined : 'primary'} isDisabled={props.queued || !props.modelsReady || props.notLinked !== null || props.missing !== null} onPress={props.onTranscribe} aria-label={`${transcribeWords}: ${f.label}`}>
              {transcribeWords}
            </Button>
          )}
          {!importFailed && (
            <Button isDisabled={!done} onPress={props.onExport} aria-label={`Export ${f.label}…`}>
              Export…
            </Button>
          )}
          <Button isDisabled={props.busy} onPress={props.onDetails} aria-label={`Details of ${f.label}`}>
            Details…
          </Button>
          {(props.notLinked || props.missing) && (
            <Button onPress={props.onChooseFile} aria-label={`Choose the file of ${f.label}…`}>
              Choose file…
            </Button>
          )}
          {!props.queued && (
            <Button className="quiet" onPress={props.onRemove} aria-label={`Remove ${f.label} from the project${done ? '…' : ''}`}>
              {done ? 'Remove…' : 'Remove'}
            </Button>
          )}
        </div>
      )}
      {props.notLinked && (
        <p className="hint">
          Not linked: {props.notLinked === 'network' ? "the project names a place that is not on one of this computer's drives, which is never opened." : 'nobody here has agreed to use this recording yet.'}
        </p>
      )}
      {props.missing && (
        <p className="error">
          The recording is not where it was: <span className="path">{props.missing}</span>. Put it back there, or use Choose file to say where it is now.
        </p>
      )}
      {f.error && !props.missing && <p className="error">{sentence(importFailed ? `It could not be imported: ${f.error}` : f.error)}</p>}
    </li>
  );
}

function TranscriptView({ transcript: t, expected }: { transcript: Transcript; expected: number | null }) {
  const names = useMemo(() => new Map(t.speakers.map((s) => [s.id, s.name?.trim() || s.label])), [t]);
  // Several speakers who hardly speak, when nobody said how many to expect, are most often one voice split up.
  const brief = expected ? 0 : t.speakers.filter((s) => t.turns.filter((x) => x.speaker === s.id).reduce((n, x) => n + x.end - x.start, 0) < 10).length;
  const low = t.turns.reduce((n, turn) => n + turn.words.filter((w) => w.confidence < LOW_CONFIDENCE).length, 0);
  return (
    <>
      <p className="hint">
        {t.turns.length} turns, {t.speakers.length} speaker{t.speakers.length === 1 ? '' : 's'}. Edit opens it beside the recording, to correct it.
        {low > 0 && ` ${low} word${low === 1 ? '' : 's'} the recognizer was unsure of ${low === 1 ? 'is' : 'are'} tinted.`}
      </p>
      {t.speakers.length > 2 && brief > 1 && (
        <p className="hint">
          {brief} of the speakers say less than 10 seconds each, so one person may have been split into several. If you know how many people speak, use Edit, Speakers, Find the speakers again.
        </p>
      )}
      <div className="turns" role="document" aria-label="Transcript">
        {t.turns.map((turn, i) => (
          <p key={i} className={`turn speaker-${(t.speakers.findIndex((s) => s.id === turn.speaker) % 8) + 1}`}>
            <span className="time">[{hms(turn.start)}]</span> <strong className="who">{names.get(turn.speaker) ?? turn.speaker}:</strong>{' '}
            {turn.words.map((w, j) => (
              <span key={j}>
                {w.confidence < LOW_CONFIDENCE ? (
                  <mark className="unsure" title={`Recognizer was ${Math.round(w.confidence * 100)}% sure`}>
                    {w.text}
                  </mark>
                ) : (
                  w.text
                )}{' '}
              </span>
            ))}
          </p>
        ))}
      </div>
    </>
  );
}

function ModelsPanel(props: { models: ModelStatus; settings: Settings; install: InstallEvent | null; onNotice: (s: string) => void; onStatus: (m: ModelStatus) => void }) {
  const pr = props.install?.progress;
  return (
    <section className="models" aria-labelledby="models-heading">
      <h2 id="models-heading">Speech models</h2>
      <p>
        Prism Transcribe needs its speech models once: about {props.models.download_mb} MB to download, kept in <code>{props.models.dir}</code> and
        shared with other suite tools. They run on this computer; nothing you record is sent anywhere.
      </p>
      <p role="status" className="hint">
        Not installed yet: {modelsProblem(props.models)}
      </p>
      {pr ? (
        <ProgressBar aria-label="Downloading the speech models" value={(pr.pack_done / pr.pack_total) * 100}>
          {({ percentage }) => (
            <>
              <span>
                Downloading {Math.round(pr.pack_done / 1e6)} of {Math.round(pr.pack_total / 1e6)} MB ({Math.round(percentage ?? 0)}%)
              </span>
              <div className="bar">
                <div className="fill" style={{ width: `${percentage}%` }} />
              </div>
            </>
          )}
        </ProgressBar>
      ) : null}
      {pr ? (
        <div className="row">
          <Button onPress={() => api.cancel()} aria-label="Cancel the speech model download">
            Cancel
          </Button>
        </div>
      ) : (
        <div className="row">
          <Button
            className="primary"
            isDisabled={props.settings.offline}
            onPress={() => api.modelsInstall().catch((e) => props.onNotice(message(e)))}
          >
            Download the speech models
          </Button>
          <Button
            onPress={async () => {
              const z = await open({ title: 'Import the speech models from an offline zip', filters: [{ name: 'Zip', extensions: ['zip'] }] });
              if (typeof z !== 'string') return;
              try {
                props.onStatus(await api.modelsImportZip(z));
                props.onNotice('The speech models are installed and checked.');
              } catch (e) {
                props.onNotice(message(e));
              }
            }}
          >
            Import from an offline zip…
          </Button>
          {props.settings.offline && <span className="hint">Offline is on, so nothing can be downloaded. Turn it off in Settings, or use an offline zip.</span>}
        </div>
      )}
    </section>
  );
}

function NewProjectDialog(props: { isOpen: boolean; onClose: () => void; onCreated: (p: ProjectView) => void; onError: (s: string) => void }) {
  const [name, setName] = useState('');
  const [dir, setDir] = useState('');
  useEffect(() => {
    if (props.isOpen) {
      setName('');
      setDir('');
    }
  }, [props.isOpen]);
  return (
    <ModalOverlay isOpen={props.isOpen} onOpenChange={(o) => !o && props.onClose()} isDismissable>
      <Modal>
        <Dialog>
          <Heading slot="title">New project</Heading>
          <TextField value={name} onChange={setName} autoFocus>
            <Label>Name</Label>
            <Input placeholder="Teacher interviews, spring" />
          </TextField>
          <div className="row">
            <span className="path">{dir || 'No folder chosen'}</span>
            <Button
              onPress={async () => {
                const d = await open({ directory: true, title: 'Choose a folder for the project (an empty one is best)' });
                if (typeof d === 'string') setDir(d);
              }}
            >
              Choose folder…
            </Button>
          </div>
          <div className="row end">
            <Button onPress={props.onClose}>Cancel</Button>
            <Button
              className="primary"
              isDisabled={!name.trim() || !dir}
              onPress={async () => {
                try {
                  props.onCreated(await api.projectNew(dir, name.trim()));
                } catch (e) {
                  props.onError(message(e));
                }
              }}
            >
              Create
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

const TRACK_WORDS: Record<TrackMode, string> = {
  mixed: 'Everyone in one mix: find the speakers',
  tracks: 'One audio track per person: each track is one speaker',
  channels: 'One channel per person (left and right microphones): each channel is one speaker',
};

/** The per-file fields (T1), for an import or for a file already in the project ("Details"), with the Advanced
 * panel (T2): which pack, and one microphone per person. */
function FieldsDialog(props: { paths: string[] | null; file: MediaFile | null; onClose: () => void; onSave: (f: ImportFields, copy: boolean) => void }) {
  const [label, setLabel] = useState('');
  const [date, setDate] = useState('');
  const [interviewer, setInterviewer] = useState('');
  const [speakers, setSpeakers] = useState<number>(NaN);
  const [language, setLanguage] = useState('');
  const [note, setNote] = useState('');
  const [pack, setPack] = useState('auto');
  const [tracks, setTracks] = useState<TrackMode>('mixed');
  const [copy, setCopy] = useState(false);
  const [advanced, setAdvanced] = useState(false);
  const isOpen = !!props.paths || !!props.file;
  const many = (props.paths?.length ?? 0) > 1;
  const f = props.file;
  useEffect(() => {
    if (!isOpen) return;
    setLabel(f?.label ?? '');
    setDate(f?.date ?? '');
    setInterviewer(f?.interviewer ?? '');
    setSpeakers(f?.expected_speakers ?? NaN);
    setLanguage(f?.language ?? '');
    setNote(f?.note ?? '');
    setPack(f?.pack ?? 'auto');
    setTracks(f?.tracks ?? 'mixed');
    setCopy(false);
    setAdvanced(!!f && ((f.pack ?? null) !== null || (f.tracks ?? 'mixed') !== 'mixed'));
  }, [isOpen, f]);
  // What the file holds, when known (after import): offer only the splits that make sense.
  const canTracks = !f || (f.audio_tracks ?? 0) > 1 || f.tracks === 'tracks';
  const canChannels = !f || (f.channels ?? 0) > 1 || f.tracks === 'channels';
  const lang = languageCode(language);
  const langBad = lang === null;
  return (
    <ModalOverlay isOpen={isOpen} onOpenChange={(o) => !o && props.onClose()} isDismissable>
      <Modal>
        <Dialog>
          <Heading slot="title">{f ? `Details of ${f.label}` : `Import ${many ? `${props.paths?.length} recordings` : 'a recording'}`}</Heading>
          <p className="hint">
            Every field is optional. {many ? 'Each file is labelled with its file name; the rest applies to all of them.' : ''}
            {f && f.status === 'transcribed' ? 'Changes to the speakers or the pack apply when it is transcribed again.' : ''}
          </p>
          {!many && (
            <TextField value={label} onChange={setLabel}>
              <Label>Label</Label>
              <Input placeholder="INT-07 (the file name if left empty)" />
            </TextField>
          )}
          <TextField value={date} onChange={setDate}>
            <Label>Date recorded</Label>
            <Input placeholder="2026-03-04" />
          </TextField>
          <TextField value={interviewer} onChange={setInterviewer}>
            <Label>Interviewer</Label>
            <Input />
          </TextField>
          <NumberField value={speakers} onChange={setSpeakers} minValue={1} maxValue={20}>
            <Label>Expected number of speakers</Label>
            <Input placeholder="Found automatically if left empty" />
          </NumberField>
          <TextField value={language} onChange={setLanguage} isInvalid={langBad} validationBehavior="aria">
            <Label>Language (a code such as en, fr or ja, or its name)</Label>
            <Input placeholder="Automatic if left empty" />
            <FieldError>Write a two- or three-letter language code such as en, fr or ja, or the language's name in English, or leave it empty.</FieldError>
          </TextField>
          <TextField value={note} onChange={setNote}>
            <Label>Note</Label>
            <Input />
          </TextField>
          {!f && (
            <Checkbox isSelected={copy} onChange={setCopy}>
              <span className="box" aria-hidden="true" /> Copy the recording{many ? 's' : ''} into the project folder (for archiving)
            </Checkbox>
          )}
          <Button className="quiet" onPress={() => setAdvanced((v) => !v)} aria-expanded={advanced}>
            {advanced ? 'Hide the advanced settings' : 'Advanced settings…'}
          </Button>
          {advanced && (
            <div className="advanced">
              <RadioGroup value={pack} onChange={setPack}>
                <Label>Speech model pack</Label>
                <Radio value="auto">Automatic: the light pack, or the heavy pack for a language the light pack does not cover</Radio>
                <Radio value="light-1">Light pack (Parakeet, 25 European languages, fast on any computer)</Radio>
                <Radio value="heavy-1">Heavy pack (Whisper, about 99 languages; best with a graphics card)</Radio>
              </RadioGroup>
              <RadioGroup value={tracks} onChange={(v) => setTracks(v as TrackMode)}>
                <Label>Who is on which microphone</Label>
                <Radio value="mixed">{TRACK_WORDS.mixed}</Radio>
                <Radio value="tracks" isDisabled={!canTracks}>
                  {TRACK_WORDS.tracks}
                  {f && !canTracks ? ' (this file has one track)' : ''}
                </Radio>
                <Radio value="channels" isDisabled={!canChannels}>
                  {TRACK_WORDS.channels}
                  {f && !canChannels ? ' (this file has one channel)' : ''}
                </Radio>
              </RadioGroup>
            </div>
          )}
          <div className="row end">
            <Button onPress={props.onClose}>Cancel</Button>
            <Button
              className="primary"
              isDisabled={langBad}
              onPress={() =>
                props.onSave(
                  {
                    label: label.trim(),
                    date: date.trim() || null,
                    interviewer: interviewer.trim() || null,
                    expected_speakers: Number.isFinite(speakers) ? speakers : null,
                    language: lang || null,
                    note: note.trim() || null,
                    pack: pack === 'auto' ? null : pack,
                    tracks,
                  },
                  copy,
                )
              }
            >
              {f ? 'Save' : 'Import'}
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

function SettingsDialog(props: {
  isOpen: boolean;
  settings: Settings;
  /** The FFmpeg program found when none is set. */
  ffmpegFound: string | null;
  models: ModelStatus | null;
  install: InstallEvent | null;
  onNotice: (s: string) => void;
  onModels: (m: ModelStatus) => void;
  onClose: () => void;
  onSave: (s: Settings) => void;
}) {
  const [s, setS] = useState<Settings>(props.settings);
  const [threads, setThreads] = useState('auto');
  useEffect(() => {
    if (props.isOpen) {
      setS(props.settings);
      setThreads(props.settings.threads ? String(props.settings.threads) : 'auto');
    }
  }, [props.isOpen, props.settings]);
  return (
    <ModalOverlay isOpen={props.isOpen} onOpenChange={(o) => !o && props.onClose()} isDismissable>
      <Modal>
        <Dialog>
          <Heading slot="title">Settings</Heading>
          <Switch isSelected={s.offline} onChange={(v) => setS({ ...s, offline: v })}>
            <span className="switch" aria-hidden="true" /> Offline: make no network calls at all
          </Switch>
          <p className="hint">
            Prism Transcribe connects only when you start it: the speech-model download, and Check for updates. Offline blocks both.
            Recordings and transcripts never leave this computer either way.
          </p>
          <RadioGroup value={threads} onChange={setThreads}>
            <Label>Processor threads for transcription</Label>
            <Radio value="auto">Automatic (up to 8)</Radio>
            <Radio value="4">4</Radio>
            <Radio value="8">8</Radio>
            <Radio value="16">16</Radio>
          </RadioGroup>
          <section className="paths" aria-labelledby="paths-heading">
            <h3 id="paths-heading">Where things are</h3>
            <div className="row">
              <span className="path">
                <strong>Speech models folder:</strong> {s.model_dir || `${props.models?.dir ?? ''} (the default)`}
              </span>
              <Button
                onPress={async () => {
                  const d = await open({ directory: true, title: 'Choose the folder for the speech models' });
                  if (typeof d === 'string') setS({ ...s, model_dir: d });
                }}
                aria-label="Choose the speech models folder"
              >
                Choose folder…
              </Button>
              {s.model_dir && (
                <Button className="quiet" onPress={() => setS({ ...s, model_dir: null })}>
                  Use the default
                </Button>
              )}
            </div>
            {(s.model_dir ?? null) !== (props.settings.model_dir ?? null) && (
              <p className="hint">Models already in the old folder stay there: move them into the new one, or download or import them again.</p>
            )}
            <div className="row">
              <span className="path">
                <strong>FFmpeg (for video and other formats):</strong> {s.ffmpeg || props.ffmpegFound || 'not found'}
              </span>
              <Button
                onPress={async () => {
                  const f = await open(
                    IS_MAC
                      ? { title: 'Find the FFmpeg program (ffmpeg)' }
                      : { title: 'Find the FFmpeg program (ffmpeg.exe)', filters: [{ name: 'Program', extensions: ['exe'] }] },
                  );
                  if (typeof f === 'string') setS({ ...s, ffmpeg: f });
                }}
                aria-label="Choose the FFmpeg program"
              >
                Choose the program…
              </Button>
              {s.ffmpeg && (
                <Button className="quiet" onPress={() => setS({ ...s, ffmpeg: null })}>
                  Look for it automatically
                </Button>
              )}
            </div>
            {!s.ffmpeg && !props.ffmpegFound && <p className="hint">{FFMPEG_HOW}</p>}
          </section>
          {props.models && <HeavyPack models={props.models} settings={s} install={props.install} onWhisper={(w) => setS({ ...s, whisper: w || null })} onNotice={props.onNotice} onModels={props.onModels} />}
          <UpdatesCard />
          <section className="about" aria-labelledby="about-heading">
            <h3 id="about-heading">About and credits</h3>
            <p>Prism Transcribe is free software under the Apache License 2.0. It runs these models on this computer:</p>
            <ul>
              <li>Parakeet TDT 0.6B v3 by NVIDIA, licensed under CC BY 4.0, converted for sherpa-onnx.</li>
              <li>WeSpeaker ResNet34-LM speaker embedding (WeSpeaker project, trained on VoxCeleb), licensed under CC BY 4.0, converted for sherpa-onnx; Prism Transcribe adds one setting to the file so each recording's average is removed.</li>
              <li>Silero VAD by the Silero Team, MIT licence.</li>
              <li>With the heavy pack: Whisper large-v3-turbo by OpenAI (MIT licence), run by whisper.cpp (MIT licence) as a separate program.</li>
              <li>sherpa-onnx (Apache License 2.0) and ONNX Runtime (MIT).</li>
            </ul>
          </section>
          <div className="row end">
            <Button onPress={props.onClose}>Cancel</Button>
            <Button className="primary" onPress={() => props.onSave({ ...s, threads: threads === 'auto' ? null : Number(threads) })}>
              Save
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

function HeavyPack(props: {
  models: ModelStatus;
  settings: Settings;
  install: InstallEvent | null;
  onWhisper: (path: string) => void;
  onNotice: (s: string) => void;
  onModels: (m: ModelStatus) => void;
}) {
  const h = props.models.heavy;
  const pr = props.install?.progress;
  const heavyDownloading = pr?.file === 'ggml-large-v3-turbo.bin';
  const [gpu, setGpu] = useState<GpuStatus | null>(null);
  useEffect(() => {
    api.gpuStatus().then(setGpu, () => setGpu(null));
  }, [props.settings.whisper]);
  return (
    <section className="heavy" aria-labelledby="heavy-heading">
      <h3 id="heavy-heading">Heavy pack (optional)</h3>
      <p className="hint">
        Whisper large-v3-turbo: about 99 languages, for recordings the light pack cannot do. About {Math.round(h.download_mb / 100) / 10} GB. Best with a
        graphics card; on the processor alone it can take longer than the recording. It needs the light pack too.
      </p>
      <p role="status">{h.installed ? 'Installed and ready.' : h.message || 'Not installed.'}</p>
      {gpu?.nvidia && (
        <p className="hint">
          {gpu.in_use
            ? `Runs on the graphics card, with the GPU Voice Pack ${gpu.pack}.`
            : !gpu.whisper_cuda
              ? 'Runs on the processor: this whisper.cpp program has no graphics-card support.'
              : 'Runs on the processor. For faster speech-to-text, install the GPU Voice Pack from the Hub.'}
        </p>
      )}
      {pr && heavyDownloading ? (
        <ProgressBar aria-label="Downloading the heavy pack" value={(pr.pack_done / pr.pack_total) * 100}>
          {({ percentage }) => (
            <>
              <span>
                Downloading {Math.round(pr.pack_done / 1e6)} of {Math.round(pr.pack_total / 1e6)} MB ({Math.round(percentage ?? 0)}%)
              </span>
              <div className="bar">
                <div className="fill" style={{ width: `${percentage}%` }} />
              </div>
            </>
          )}
        </ProgressBar>
      ) : null}
      {pr && heavyDownloading ? (
        <div className="row">
          <Button onPress={() => api.cancel()} aria-label="Cancel the heavy pack download">
            Cancel
          </Button>
        </div>
      ) : (
        <div className="row">
          {!h.installed && (
            <Button isDisabled={props.settings.offline || !!pr} onPress={() => api.modelsInstall('heavy-1').catch((e) => props.onNotice(message(e)))}>
              Download the heavy pack
            </Button>
          )}
          <Button
            onPress={async () => {
              const z = await open({ title: 'Import the heavy pack from an offline zip', filters: [{ name: 'Zip', extensions: ['zip'] }] });
              if (typeof z !== 'string') return;
              try {
                props.onModels(await api.modelsImportZip(z, 'heavy-1'));
                props.onNotice('The heavy pack is installed and checked.');
              } catch (e) {
                props.onNotice(message(e));
              }
            }}
          >
            Import from an offline zip…
          </Button>
        </div>
      )}
      <div className="row">
        <span className="path">{props.settings.whisper || h.program || 'whisper.cpp program not found'}</span>
        <Button
          onPress={async () => {
            const f = await open({ title: 'Find the whisper.cpp program (whisper-cli.exe)', filters: [{ name: 'Program', extensions: ['exe'] }] });
            if (typeof f === 'string') props.onWhisper(f);
          }}
        >
          Choose the program…
        </Button>
        {props.settings.whisper && (
          <Button className="quiet" onPress={() => props.onWhisper('')}>
            Look for it automatically
          </Button>
        )}
      </div>
    </section>
  );
}
