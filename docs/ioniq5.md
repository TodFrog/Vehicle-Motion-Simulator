# Hyundai IONIQ 5 reference vehicle

Choose **내 차량 보관함** (Ctrl+G) → **Hyundai IONIQ 5** → **이 차 사용**, or use the reference SUV link above the seven generic bodies. This built-in example occupies no user slot. Choosing it replaces the vehicle parameters and keeps the road friction, speed, duration and solver settings. Save an edited copy under SUV to keep it. The **24 slots per class** apply to saved copies.

The example represents a Korean-market Long Range 2WD with 19-inch wheels, 84 kWh and no built-in camera option. It uses an original simplified 3D body. No manufacturer CAD, logos, photos, ECU data or commercial solver files are distributed. This independent model has no manufacturer endorsement or validation against measurements of a production vehicle.

## Public specifications

| Property | Published value | How VMS uses it |
|---|---|---|
| Overall length, width and height | 4.655, 1.890, 1.605 m | Reference body and traffic geometry |
| Wheelbase, front and rear overhangs | 3.000, 0.865, 0.790 m | Axle separation and bumper positions |
| Front and rear tracks | 1.638 and 1.647 m | The 14-DOF model uses their mean, 1.6425 m |
| Curb mass | 2,015 kg | Sprung mass plus four equal unsprung masses. No generic payload or second battery mass is added |
| Maximum motor output and torque | 168 kW and 350 N·m | Inputs to an estimated rear-axle torque envelope |
| Battery capacity | 84 kWh | Identifies the variant. Energy consumption and charge state are outside this model |

Source for these values is the [Hyundai Korea IONIQ 5 catalog, PDF page 23, specifications and efficiency table](https://www.hyundai.com/contents/repn-car/catalog/ioniq5-catalog.pdf#page=23). Other years, markets, tires and options can have different values.

The [Hyundai technical guide, tire table](https://dmassets.hyundai.com/is/content/hyundaiautoever/IONIQ_5_Tech_and_Spec_Guidepdf#page=4) lists 235/55 R19 tires. The nominal radius is `0.235 × 0.55 + 19 × 0.0254 / 2 = 0.37055 m`. The model uses that radius for contact and torque conversion. It does not estimate a loaded rolling radius.

## Assumptions to check before using the results

- **Mass distribution and suspension.** The front share of sprung mass is 49%, the assumed centre-of-gravity height is 0.54 m and ground clearance for rendering is 0.16 m. The [vehicle catalog](../crates/vms-vehicle/CATALOG.md) supplies estimated inertia, suspension, wheel mass, tire and damping characteristics. A reference name does not make these measured values.
- **Drive.** At full accelerator the wheel torque limit is `350 × 10.5 × 0.95 = 3491.25 N·m` across the rear axle. The power cap is `168 × 0.95 = 159.6 kW`. The reduction ratio and efficiency are assumptions. Output tapers to zero between 48 and 51 m/s of wheel peripheral speed. There is no production traction control, regenerative blending or battery model.
- **Drag.** The [Hyundai IONIQ 5 brochure for another market, page 5](https://www.hyundai.com/content/dam/hyundai/kw/en/data/marketing/brochure/product/ioniq5/IONIQ-5-ENG.pdf#page=5) reports a drag coefficient of 0.288. VMS borrows it as an estimate for this trim, with frontal area `1.890 × 1.605 × 0.84 ≈ 2.548 m²` and air density 1.225 kg/m³. Individual inputs can override them.
- **Sensors.** The vehicle selection leaves the current sensor configuration alone. [Optional layouts](sensor-layouts.md) use mounting regions from separate US manuals. Positions, orientations and measurement properties are simulated. Verify them after changing a body.
- **Comparisons.** Use data for the same trim, tire, loading and test conditions to calibrate unknown parameters. Evaluate on separate measurements. Repeating a simulation checks reproducibility. It cannot establish vehicle accuracy by itself.

## Reproduce a run

```powershell
.\vms.exe create --scenario cruise-flat --vehicle ioniq5 --speed-kmh 36 --duration-s 16 --out car.json
.\vms.exe plan car.json
.\vms.exe run car.json
```

The [example case](../examples/full/ioniq5.json) records the expanded parameters. The case identifier is `full-car-14@1.4.0` with `vehicle.design.variant = "ioniq5-kr-lr-rwd-19-v1"`. The reference uses longitudinal drag by default. Add `--aero off` to create a matching no-drag control or use `--aero on` to override drag inputs. Gasoline, diesel, hybrid or a different driven axle require choosing a generic vehicle. Older generic cases retain their original behavior.

## Open a saved test

`vehicle.design.variant` makes a saved test an IONIQ 5. Every way to open it reads this field: the list of runs, **열기**, `--run-id`, `--case`, the garage and the settings of the last session. The test then has the name, the 3D body, the side view and the vehicle values that were saved, including your own changes of mass, tires, suspension or equipment.

The name you gave a vehicle and its numbers do not decide. An SUV with the same numbers and without `variant` stays an SUV. Another energy source or driven axle turns the IONIQ 5 into an SUV, because the reference covers only the electric rear-drive car.

**현재 차종의 기본 제원과 구성으로 복원** returns an IONIQ 5 to the values on this page and removes the name you gave it. Two choices stay as they are: the road friction, and drag if you turned it off.
