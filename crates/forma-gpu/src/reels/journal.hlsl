// The camera follows the vector construction and the lettering above it.
// Anchor the tracing stock to the viewport so reframing never moves its grain.
float4 stage_ps(float4 pos:SV_Position):SV_Target {
    float2 uv=(pos.xy-rect.xy)/rect.zw;
    float2 p=scaled(uv);
    float cloud=noise(p*4.7)-.5;
    float pulp=noise(rotate(p,.28)*float2(49.,18.))-.5;
    float2 fibres=rotate(p,-.09);
    float tooth=noise(fibres*float2(16.,min(152.,rect.w*.28)))-.5;
    float3 c=PAPER+.031*cloud+.021*pulp+.016*tooth+.044*grain(uv);

    // Broken traces of a rubbed-out pencil. Keep the finest ridges wider
    // than two pixels even when the lyric view is a small floating window.
    float2 rub=rotate(p,.39);
    rub.y+=.016*cloud+.002*pulp;
    float dust=noise(rub*float2(9.,32.));
    float drag=noise(rub*float2(13.,min(367.,rect.w*.39)));
    float graphite=smoothstep(.57,.94,dust)*smoothstep(.47,.96,drag);
    c=lerp(c,DARK,.041*graphite);

    // Uneven, very dilute deposits at the periphery. Both pigments are
    // sampled from the cover. Never darken the centre under the lyrics.
    float2 edge=abs(uv-.5);
    float rim=max(edge.x,edge.y)+.16*cloud+.051*pulp+.012*tooth;
    float tide=smoothstep(.34,.58,rim);
    float stain=noise(p*6.1+13.);
    float3 dye=lerp(BASE,SPOT,.52*smoothstep(.24,.81,stain));
    c=lerp(c,dye,tide*(.027+.052*stain));
    return pigment(pos,c);
}
