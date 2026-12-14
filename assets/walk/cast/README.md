# Tim Overflow cast

Derived from the five authorized characters in Tim Moore's 3D portfolio project (its `public/models` folder, not part of this repo). Portfolio originals are unchanged. Rebuild with Blender and `scripts/build-overflow-cast.py`. Each model is imported into a fresh scene, retains its own rig and animations, and is reduced to 38% geometry for a bounded 24-character crowd. Human and Cat use the portfolio's corrected `texture_0_new.webp` and `texture_cat.webp`; the other models keep their embedded textures. Stale emission maps are removed.

Action mappings come from `3dportfolio/src/components/Character.tsx`, not guessed from clip names:

| Character | Dance | Fall | Recovery |
| --- | --- | --- | --- |
| Human | Fast_Lightning | Stand_and_Chat | Run_to_Walk_Transition |
| Artist | Call_Gesture | falling_down | Fast_Lightning |
| Business | Running | Swim_Idle | falling_down |
| Cat | Fall4 | Jump_with_Arms_and_Legs_Open | No mapped recovery; uses pop-ups |
| Strong | Look_Around_Dumbfounded | Idle_02 | Walking → Swim_Idle |

The Dance Floor (Tim Overflow) uses a white spherical stage and a sound-reactive colored void. The five characters cycle evenly with notes, primarily popping up to dance or gesture. Some fall, then play the mapped recovery before dancing. Scene switches clear the crowd; geometry and materials remain shared, while every actor owns its animation mixer and skeleton.

The stage is now a broad 24 m radius, 6 m rise cushion. CPU contact height and GPU displacement share the same damped landing response; the surface has a soft fabric sheen and fine grain. Cast placements span the mound with occasional central arrivals. As the crowd builds, older actors enter the existing fall pose and tumble procedurally downhill, leaving at full size before being cleaned up beyond the view. This uses a lightweight slope/gravity model, not new rolling animation clips or a full ragdoll simulation. The void palette follows the supplied reference: blue, midnight violet, warm red, and restrained pale accents.
