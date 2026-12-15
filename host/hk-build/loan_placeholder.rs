{
    let mut rooms = [[255u8; 11]; SCENE_MODULES.len()];
    let mut i = 0;
    while i < rooms.len() {
        let mut j = 0;
        while j < 11 {
            rooms[i][j] = 192 | ((i + j) & 63) as u8;
            j += 1;
        }
        i += 1;
    }
    rooms
}
