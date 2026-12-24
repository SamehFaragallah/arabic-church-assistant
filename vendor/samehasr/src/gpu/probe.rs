/// Lists the graphics adapters wgpu sees.
pub fn list() -> Vec<String> {
    let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
    d.backends = wgpu::Backends::PRIMARY;
    let inst = wgpu::Instance::new(d);
    let ads = pollster::block_on(inst.enumerate_adapters(wgpu::Backends::PRIMARY));
    ads.iter().map(|a| {
        let i = a.get_info();
        let l = a.limits();
        format!("{:?} {} ({:?}, driver {}), max storage binding {} MB, max buffer {} MB, features {:?}",
                i.backend, i.name, i.device_type, i.driver_info, l.max_storage_buffer_binding_size / (1 << 20), l.max_buffer_size >> 20,
                a.features() & (wgpu::Features::SHADER_F16 | wgpu::Features::SUBGROUP | wgpu::Features::TIMESTAMP_QUERY))
    }).collect()
}
