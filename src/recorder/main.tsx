// Recorder window (label `recorder`): record, transcribe files, pending audios.
import { mount } from "../shared/bootstrap";
import { App } from "./App";

// No custom background: no recorder rule paints it, and its dark/light ink
// would put dark text on the recorder's dark wells and keys.
void mount(<App />);
