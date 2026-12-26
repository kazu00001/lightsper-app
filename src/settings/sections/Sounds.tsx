import { Play, Square } from "lucide-react";
import { useEffect, useState } from "react";
import { SOUND_PAIRS, playSound, resolvePair, warmUpSounds } from "../../shared/sounds";
import { Field, Group, IconButton, Toggle } from "../../shared/ui";
import { useRovingChoice } from "../../shared/ui/roving";
import { SectionHeader } from "../parts";
import { ListenPair, VolumeMeter } from "./SoundControls";
import { useSectionSave } from "../useSectionSave";

export function SoundsSection() {
  const sv = useSectionSave();
  const lab = useRovingChoice();
  const saved = sv.settings.sounds;
  const s = { ...saved, pair: resolvePair(saved.pair) };
  const [volume, setVolume] = useState(Math.round(s.volume * 100));
  useEffect(() => setVolume(Math.round(s.volume * 100)), [s.volume]);
  useEffect(() => warmUpSounds(), []);

  const vol = volume / 100;

  return (
    <>
      <SectionHeader id="sounds" save={sv} />

      <Group title="Sonidos de grabación">
        <Field label="Sonidos de inicio y fin de grabación" hint="Suenan al empezar y al terminar un dictado o un video.">
          <Toggle label="Sonidos de inicio y fin" checked={s.enabled} onChange={(enabled) => sv.save({ sounds: { enabled } })} />
        </Field>
        <Field label="Escuchar el par elegido" hint={SOUND_PAIRS.find((p) => p.id === s.pair)?.name}>
          <ListenPair onPlay={(start) => playSound(s.pair, start, vol)} />
        </Field>
        <Field label="Volumen">
          <VolumeMeter
            value={volume}
            onChange={setVolume}
            onCommit={(v) => {
              sv.save({ sounds: { volume: v / 100 } });
              playSound(s.pair, true, v / 100);
            }}
          />
        </Field>
      </Group>

      <Group title="Laboratorio de sonido" aside={<span className="muted small">{SOUND_PAIRS.length} pares para elegir</span>}>
        <div {...lab} className="sound-lab" role="radiogroup" aria-label="Par de sonidos">
          {SOUND_PAIRS.map((p) => {
            const on = p.id === s.pair;
            return (
              <div key={p.id} className={`sound-card ${on ? "is-on" : ""}`}>
                <button
                  type="button"
                  role="radio"
                  aria-checked={on}
                  className="sound-card__pick"
                  onClick={() => {
                    sv.save({ sounds: { pair: p.id } });
                    playSound(p.id, true, vol);
                  }}
                >
                  <strong>{p.name}</strong>
                  <span>{p.description}</span>
                </button>
                <div className="sound-card__play">
                  <IconButton size="s" label={`Escuchar inicio de ${p.name}`} onClick={() => playSound(p.id, true, vol)}>
                    <Play size={14} />
                  </IconButton>
                  <IconButton size="s" label={`Escuchar fin de ${p.name}`} onClick={() => playSound(p.id, false, vol)}>
                    <Square size={12} />
                  </IconButton>
                </div>
              </div>
            );
          })}
        </div>
      </Group>
    </>
  );
}
