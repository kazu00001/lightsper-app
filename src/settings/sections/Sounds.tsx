import { Play, Square } from "lucide-react";
import { useEffect, useState } from "react";
import { SOUND_CREDITS, SOUND_PAIRS, playSound, warmUpSounds } from "../../shared/sounds";
import { Button, Field, Group, IconButton, Slider, Toggle } from "../../shared/ui";
import { SectionHeader } from "../parts";
import { useSectionSave } from "../useSectionSave";

export function SoundsSection() {
  const sv = useSectionSave();
  const s = sv.settings.sounds;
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
          <Button size="s" icon={<Play size={13} />} onClick={() => playSound(s.pair, true, vol)}>
            Inicio
          </Button>
          <Button size="s" icon={<Square size={12} />} onClick={() => playSound(s.pair, false, vol)}>
            Fin
          </Button>
        </Field>
        <Field label="Volumen">
          <Slider
            label="Volumen"
            min={0}
            max={100}
            step={5}
            value={volume}
            format={(v) => `${v} %`}
            onChange={setVolume}
            onCommit={(v) => {
              sv.save({ sounds: { volume: v / 100 } });
              playSound(s.pair, true, v / 100);
            }}
          />
        </Field>
      </Group>

      <Group title="Laboratorio de sonido" aside={<span className="muted small">{SOUND_PAIRS.length} pares para elegir</span>}>
        <div className="sound-lab" role="radiogroup" aria-label="Par de sonidos">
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
                    <Play size={13} />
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

      <Group title="Créditos">
        <p className="group-text">{SOUND_CREDITS}</p>
      </Group>
    </>
  );
}
