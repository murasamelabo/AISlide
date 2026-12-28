import { useRef, useState } from 'react'
import { Check, Search, Upload } from 'lucide-react'
import { fileBase64 } from './api'
import type { ImageEditInput, PresetPhotoCatalog } from './types'

/** A PNG or JPEG, or a preset photo by its name, such as `photo:meeting`. */
export type NewPicture = Pick<ImageEditInput, 'base64' | 'mime_type'>

const groups = { business: 'Business', general: 'General' }
/** Small copies of the photos, which `tools/prepare-photos.mjs --small` makes. The photos themselves stay in the core, which takes one request at a time: the grid would keep it from any edit. */
const thumbnails = import.meta.glob<string>('./assets/photos/*.jpg', { eager: true, query: '?url', import: 'default' })

/** A choice between the preset photos and a file. */
export function PicturePanel({ action, catalog, onInsert, onBusy }: { action: string; catalog: PresetPhotoCatalog; onInsert: (picture: NewPicture) => Promise<void>; onBusy: (busy: boolean) => void }) {
  const [query, setQuery] = useState('')
  const [selected, setSelected] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const input = useRef<HTMLInputElement>(null)
  const terms = query.trim().toLowerCase().split(/\s+/).filter(Boolean)
  const matches = catalog.photos.filter(({ name, subject, shows }) => terms.every((term) => [name, subject.en, subject.ja, shows.en, shows.ja].join(' ').toLowerCase().includes(term)))
  const chosen = matches.find((photo) => photo.name === selected)
  async function insert(read: () => Promise<NewPicture>) {
    if (busy) return
    setBusy(true); onBusy(true); setError('')
    try { await onInsert(await read()) }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)) }
    finally { setBusy(false); onBusy(false) }
  }
  async function read(file: File): Promise<NewPicture> {
    if (file.type !== 'image/png' && file.type !== 'image/jpeg') throw new Error('Choose a PNG or JPEG picture')
    if (file.size > 1024 * 1024) throw new Error('Picture must be at most 1 MiB')
    return { base64: await fileBase64(file), mime_type: file.type }
  }
  return <div className="asset-panel">
    <div className="asset-toolbar"><label className="part-search"><Search size={16} aria-hidden="true" /><input aria-label="Search photos" placeholder="Search photos" value={query} disabled={busy} onChange={(event) => setQuery(event.target.value)} /></label>
      <button type="button" className="secondary" disabled={busy} onClick={() => input.current?.click()}><Upload size={17} />Choose file</button>
      <input ref={input} type="file" accept="image/png,image/jpeg" hidden aria-label="Open image file" onChange={(event) => { const file = event.target.files?.[0]; event.target.value = ''; if (file) void insert(() => read(file)) }} /></div>
    <section className="photo-groups" aria-label="Preset photos">
      {Object.entries(groups).map(([group, name]) => { const photos = matches.filter((photo) => photo.group === group); return photos.length > 0 && <div key={group} role="group" aria-label={name}><h3>{name}</h3>
        <div className="photo-grid">{photos.map((photo) => <button type="button" key={photo.name} aria-pressed={photo === chosen} title={photo.shows.en} disabled={busy} onClick={() => setSelected(photo.name)}>
          <img src={thumbnails[`./assets/photos/${photo.name}.jpg`]} width={300} height={200} alt="" /><span>{photo.subject.en}</span></button>)}</div></div> })}
      {!matches.length && <p>No matching photos</p>}
    </section>
    {error && <p className="error asset-error" role="alert">{error}</p>}
    <footer className="asset-actions"><div className="photo-about"><span role="status">{busy ? 'Adding picture' : chosen?.shows.en ?? `${matches.length} photos`}</span><small>{catalog.origin} ({catalog.license.split('-')[0]})</small></div>
      <button type="button" className="primary" disabled={busy || !chosen} onClick={() => { if (chosen) void insert(async () => ({ base64: `photo:${chosen.name}`, mime_type: 'image/jpeg' })) }}><Check size={17} />{action}</button></footer>
  </div>
}