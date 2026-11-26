// Settings window (opened from the tray, onboarding or other modules).
import { mount } from "../shared/bootstrap";
import { SettingsApp } from "./App";
import "./settings.css";

mount(<SettingsApp />, { allowBackground: true });
