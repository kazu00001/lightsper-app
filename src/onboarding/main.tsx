// First-run guide window (opened by the core when onboardingDone is false).
import { mount } from "../shared/bootstrap";
import "../settings/settings.css";
import { Onboarding } from "./Onboarding";
import "./onboarding.css";

mount(<Onboarding />, { allowBackground: true });
