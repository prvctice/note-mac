// The desktop's devices: Settings → Audio and MIDI (src/ui/panels/settings-panel.ts) show and set the native output,
// input and keyboards from the session's published state. Nothing here draws: the browser's microphone, output choice
// and Web Audio test tone do not run in this host, so the platform's devices are an input with no stream and the
// system output for the take player.
import type {DeviceSetupOptions,AudioInput,AudioOutput} from '../input/device-setup.js';
export function createDesktopDevices(_options:DeviceSetupOptions):{input:AudioInput;output:AudioOutput} {
    return {
        input:{constraints:()=>({audio:false,video:false}),cloneStream:()=>null,releaseStream:()=>false},
        output:{route:async()=>{}}, // The retained media player uses the system output.
    };
}
