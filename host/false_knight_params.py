"""The False Knight's guest constants, with what the 60 Hz tick and his scale change.

Kept out of host/false_knight.py because every region's cook imports that module, so an edit there recooks all of them
while no cooked byte depends on these numbers. shared/hk-sim/src/false_knight.rs is checked against this table.
"""
import false_knight as fk


def guest_params():
    fields = fk.generated_false_knight_params()
    # `Run Antic` multiplies the run speed by the transform's scale.
    fields['RUN_SPEED'] = round(fk.RUN_SPEED * fk.BODY_SCALE * 65536)
    # Per 50 Hz FixedUpdate in the source, per 60 Hz tick in the guest.
    fields['RISE_MULTIPLIER'] = round(fk.RISE_MULTIPLIER ** (5 / 6) * 65536)
    fields['FALL_MULTIPLIER'] = round(fk.FALL_MULTIPLIER ** (5 / 6) * 65536)
    return fields
