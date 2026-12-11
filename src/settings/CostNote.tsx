// A short line under an option that spends more of the user's Groq account.
// The figures are estimates from Groq's public prices: Whisper Large v3 costs
// about 2.8x Turbo per hour of audio, and the text model behind the polish
// and voice edit costs about as much as transcribing a short dictation.

import { Coins } from "lucide-react";

export const GROQ_COST = {
  polish: "Usa más tokens de Groq: cada dictado pasa también por un modelo de texto y puede gastar hasta el doble. Con la clave gratis llegás antes al límite diario.",
  voiceEdit: "Usa tokens de Groq en cada edición. Cuanto más largo el texto seleccionado, más gasta: un párrafo, más o menos lo mismo que un dictado.",
  largeV3: "Gasta unas 3 veces más que Turbo por cada minuto de audio.",
  video: "Con Groq, cada minuto de video gasta lo mismo que un minuto de dictado: los videos largos suman más.",
} as const;

export function CostNote({ children }: { children: string }) {
  return (
    <p className="cost-note">
      <Coins size={14} aria-hidden="true" />
      <span>{children}</span>
    </p>
  );
}
